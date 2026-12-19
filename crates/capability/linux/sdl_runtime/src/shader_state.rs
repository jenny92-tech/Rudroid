//! INPUT:  successful context/source/compile/link/binary lifecycle notifications
//! OUTPUT:  bounded per-share-group executable shader/program metadata
//! POS:    safe state machine; pending source never changes the current linked executable
#![forbid(unsafe_code)]
use super::shader_cache::{AttribBinding, ProgramSource, ShaderStage};
use std::collections::HashMap;
#[derive(Default, Clone)]
struct Shader {
    pending: bool,
    compiled: bool,
    pending_stage: Option<(u32, String)>,
    compiled_stage: Option<(u32, String)>,
}
#[derive(Default, Clone)]
struct ProgramMeta {
    bindings: HashMap<String, u32>,
    uncacheable: bool,
}
#[derive(Default)]
pub(super) struct State {
    groups: HashMap<usize, (u64, u64)>,
    next: u64,
    bindings: HashMap<u64, (u32, bool)>,
    shaders: HashMap<(u64, u32), Shader>,
    programs: HashMap<(u64, u32), bool>,
    program_meta: HashMap<(u64, u32), ProgramMeta>,
    program_meta_overflow: bool,
}
impl State {
    fn serial(&mut self) -> u64 {
        self.next = self.next.checked_add(1).expect("shader identity exhausted");
        self.next
    }
    pub fn group(&self, context: usize) -> u64 {
        self.groups.get(&context).map_or(0, |p| p.0)
    }
    pub fn context_group(&mut self, context: usize) -> u64 {
        if context == 0 { return 0; }
        self.ensure(context); self.group(context)
    }
    fn ensure(&mut self, context: usize) {
        if !self.groups.contains_key(&context) {
            let id = self.serial();
            self.groups.insert(context, (id, id));
        }
    }
    pub fn add_context(&mut self, context: usize, share: usize) {
        let group = if share == 0 {
            self.serial()
        } else {
            self.ensure(share);
            self.group(share)
        };
        let id = self.serial();
        self.groups.insert(context, (group, id));
    }
    pub fn binding(&mut self, context: usize, program: u32, install: bool) -> bool {
        self.ensure(context);
        let id = self.groups[&context].1;
        let previous = self.bindings.get(&id).copied();
        let previous = previous
            .filter(|(p, _)| *p == program)
            .map(|(_, skip)| skip);
        let skip = if program == 0 {
            false
        } else if install {
            self.program(context, program).or(previous).unwrap_or(false)
        } else {
            previous
                .or_else(|| self.program(context, program))
                .unwrap_or(false)
        };
        self.bindings.insert(id, (program, skip));
        skip
    }
    pub fn forget_context(&mut self, context: usize) -> Option<u64> {
        let group = self.group(context);
        if let Some((_, id)) = self.groups.remove(&context) {
            self.bindings.remove(&id);
        }
        if !self.groups.values().any(|g| g.0 == group) {
            self.shaders.retain(|(g, _), _| *g != group);
            self.programs.retain(|(g, _), _| *g != group);
            self.program_meta.retain(|(g, _), _| *g != group);
            return (group != 0).then_some(group);
        }
        None
    }
    pub fn source(&mut self, context: usize, shader: u32, marked: bool) {
        self.source_with_stage(context, shader, marked, None);
    }
    pub fn source_with_stage(
        &mut self,
        context: usize,
        shader: u32,
        marked: bool,
        stage: Option<(u32, String)>,
    ) {
        self.ensure(context);
        let key = (self.group(context), shader);
        if self.shaders.len() < 4096 || self.shaders.contains_key(&key) {
            let entry = self.shaders.entry(key).or_default();
            entry.pending = marked;
            entry.pending_stage = stage;
        }
    }
    pub fn compiled(&mut self, context: usize, shader: u32) {
        let key = (self.group(context), shader);
        if let Some(s) = self.shaders.get_mut(&key) {
            s.compiled = s.pending;
            s.compiled_stage = s.pending_stage.clone();
        }
    }
    pub fn forget_shader(&mut self, context: usize, shader: u32) {
        self.shaders.remove(&(self.group(context), shader));
    }
    pub fn shader_binary(&mut self, context: usize, shader: u32) {
        self.source_with_stage(context, shader, false, None);
        self.compiled(context, shader);
    }
    pub fn bind_attrib_location(&mut self, context: usize, program: u32, index: u32, name: String) {
        if name.is_empty() || name.len() > 256 {
            self.mark_program_uncacheable(context, program);
            return;
        }
        self.ensure(context);
        let key = (self.group(context), program);
        if self.program_meta.len() < 4096 || self.program_meta.contains_key(&key) {
            let meta = self.program_meta.entry(key).or_default();
            if meta.bindings.len() < 128 || meta.bindings.contains_key(&name) {
                meta.bindings.insert(name, index);
            } else {
                meta.uncacheable = true;
            }
        } else {
            self.program_meta_overflow = true;
        }
    }
    pub fn mark_program_uncacheable(&mut self, context: usize, program: u32) {
        self.ensure(context);
        let key = (self.group(context), program);
        if self.program_meta.len() < 4096 || self.program_meta.contains_key(&key) {
            self.program_meta.entry(key).or_default().uncacheable = true;
        } else {
            self.program_meta_overflow = true;
        }
    }
    pub fn program_source(
        &self,
        context: usize,
        program: u32,
        attached: &[u32],
    ) -> Option<ProgramSource> {
        if attached.is_empty() {
            return None;
        }
        let group = self.group(context);
        if group == 0 {
            return None;
        }
        let bindings = match self.program_meta.get(&(group, program)) {
            Some(meta) if meta.uncacheable => return None,
            Some(meta) => meta
                .bindings
                .iter()
                .map(|(name, index)| AttribBinding {
                    name: name.clone(),
                    index: *index,
                })
                .collect(),
            None if self.program_meta_overflow => return None,
            None => Vec::new(),
        };
        let mut stages = Vec::with_capacity(attached.len());
        for shader in attached {
            let entry = self.shaders.get(&(group, *shader))?;
            let (kind, source) = entry.compiled_stage.as_ref()?;
            stages.push(ShaderStage {
                kind: *kind,
                source: source.clone(),
            });
        }
        ProgramSource::canonical(stages, bindings)
    }
    pub fn linked(&mut self, context: usize, program: u32, attached: &[u32]) {
        self.ensure(context);
        let group = self.group(context);
        let skip = attached.iter().any(|shader| {
            self.shaders
                .get(&(group, *shader))
                .is_some_and(|s| s.compiled)
        });
        self.set_program(context, program, skip);
    }
    pub fn set_program(&mut self, context: usize, program: u32, skip: bool) {
        self.ensure(context);
        let group = self.group(context);
        let own = self.groups[&context].1;
        // Shared-object changes need not propagate immediately to peer contexts. A peer
        // forwards draws until an explicit bind, so either old or new executables render.
        for (g, id) in self.groups.values() {
            if *g == group && *id != own {
                if let Some((p, skip)) = self.bindings.get_mut(id) {
                    if *p == program {
                        *skip = false;
                    }
                }
            }
        }
        let key = (group, program);
        if self.programs.len() < 4096 || self.programs.contains_key(&key) {
            self.programs.insert(key, skip);
        }
    }
    pub fn program(&self, context: usize, program: u32) -> Option<bool> {
        self.programs.get(&(self.group(context), program)).copied()
    }
    pub fn delete_program(&mut self, context: usize, program: u32) {
        let key = (self.group(context), program);
        self.programs.remove(&key);
        self.program_meta.remove(&key);
    }
}
#[cfg(test)]
#[path = "../tests/unit/shader_state.rs"]
mod tests;
