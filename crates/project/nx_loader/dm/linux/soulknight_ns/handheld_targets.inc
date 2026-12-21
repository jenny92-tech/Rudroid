/* NVN can register a window on the guest thread before replay sees it.
 * Serials are immutable and unique. Losing a registration only opts out. */
static _Atomic uint64_t soul_window_ids[4];
static _Atomic unsigned soul_window_next;
static void soul_register_window(uint64_t serial) {
    unsigned slot=atomic_fetch_add(&soul_window_next,1)%4;
    atomic_store(&soul_window_ids[slot],serial);
}
static int soul_bound_window(const p_set_rt *rt) {
    if(!G.soul_targets.width||rt->n!=1||!rt->color[0])return 0;
    for(unsigned i=0;i<4;i++){
        uint64_t serial=atomic_load(&soul_window_ids[i]);
        if(serial==rt->color[0]->serial)return soul_window_pair(rt,serial);
    }
    return 0;
}

/* Any use outside the handheld window (sampling, transfer, CPU access,
 * a larger scissor or a different attachment pair) needs the NVN extent.
 * Promote once, preserving every rendered texel. Old submissions can still
 * reference the previous image. Reserve storage usage now where supported
 * because texture_adopt_backing retains exactly one previous allocation. */
static void soul_restore_target(VTexture *t) {
    VTexture full=*t;
    full.width=t->source.d.width;full.height=t->source.d.height;
    full.usage=texture_initial_usage(&full,1);
    CHECK(texture_image_allocate(&full));
    full.layout=VK_IMAGE_LAYOUT_UNDEFINED;full.mixed=0;memset(full.lvl,0,sizeof full.lvl);
    all_barrier();
    if(t->layout!=VK_IMAGE_LAYOUT_UNDEFINED){
        texture_transition(t,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
        texture_transition(&full,VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL);
        VkImageAspectFlags planes=aspect(t->format);
        for(unsigned plane=VK_IMAGE_ASPECT_COLOR_BIT;plane<=VK_IMAGE_ASPECT_STENCIL_BIT;plane<<=1){
            if(!(planes&plane))continue;
            VkImageCopy copy={.srcSubresource={plane,0,0,1},.dstSubresource={plane,0,0,1},
                .extent={t->width,t->height,1}};
            vkCmdCopyImage(S.command,t->image,t->layout,full.image,full.layout,1,&copy);
        }
        texture_transition(&full,VK_IMAGE_LAYOUT_GENERAL);
    }
    texture_adopt_backing(t,&full);
    t->width=full.width;t->height=full.height;
    if(G.profile_detail)fprintf(stderr,"[nvn-vulkan] SOUL_TARGET_RESTORED serial=%llu extent=%u,%u bound=%d colors=%d depth=%d scissor=%u,%u viewport=%g,%g\n",
        (unsigned long long)t->serial,t->width,t->height,G.soul_window_bound,G.state.rt.n,G.state.rt.depth!=NULL,
        G.state.scissor.extent.width,G.state.scissor.extent.height,G.state.viewport.width,G.state.viewport.height);
}
