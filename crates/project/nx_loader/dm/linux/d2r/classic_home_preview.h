// C196 2D portraits driven by the 94012 game's character-card update.
#pragma once

enum { CLASSIC_HOME_HIDDEN_X = -99999 };
static const char *const classic_home_names[] = {
    "ClassicHomePortraitAmazon", "ClassicHomePortraitSorceress",
    "ClassicHomePortraitNecromancer", "ClassicHomePortraitPaladin",
    "ClassicHomePortraitBarbarian", "ClassicHomePortraitDruid",
    "ClassicHomePortraitAssassin", "ClassicHomePortraitWarlock",
};
static uintptr_t classic_home_main;
static int classic_home_diagnostics;

static int classic_home_name(uintptr_t widget, char name[64]) {
    uintptr_t address;
    return widget && linux_s3_read(widget + 8, &address, sizeof address) &&
        linux_s3_read(address, name, 64) && memchr(name, 0, 64);
}

static void classic_home_update(uintptr_t panel, const uint8_t *record) {
    uint8_t selected = UINT8_MAX;
    /* The original card builder reads class from the selected record at +0x120. */
    if (record) linux_s3_read((uintptr_t)record + 0x120, &selected, 1);
    ((void (*)(uintptr_t, const uint8_t *))(classic_home_main + 0x80d32c))(panel, record);

    /* These calls run on the original UI path. Re-resolve the children on
     * each card update since closing/rebuilding the panel can replace them. */
    char name[64];
    if (!classic_home_name(panel, name) || strcmp(name, "MainMenuPanel")) return;
    DmPanelList children;
    uintptr_t pointers[128];
    if (!linux_s3_read(panel + 0x58, &children, sizeof children) ||
        !children.count || children.count > sizeof pointers / sizeof *pointers ||
        !linux_s3_read(children.pointers, pointers, children.count * sizeof *pointers)) return;

    struct {
        uintptr_t address, reflow;
        int32_t x;
        uint8_t gates[2];
    } portraits[sizeof classic_home_names / sizeof *classic_home_names] = {0};
    const size_t count = sizeof portraits / sizeof *portraits;
    for (size_t i = 0; i < children.count; i++) {
        if (!classic_home_name(pointers[i], name)) return;
        for (size_t j = 0; j < count; j++) {
            if (strcmp(classic_home_names[j], name)) continue;
            uintptr_t address = pointers[i], vtable;
            if (portraits[j].address ||
                !linux_s3_read(address, &vtable, sizeof vtable) ||
                !linux_s3_read(vtable + 0x10, &portraits[j].reflow, sizeof vtable) ||
                portraits[j].reflow < classic_home_main ||
                portraits[j].reflow - classic_home_main >= DM_NATIVE_HD_TEXT_END ||
                !linux_s3_read(address + 0x70, &portraits[j].x, sizeof portraits[j].x) ||
                (portraits[j].x != CLASSIC_HOME_HIDDEN_X && portraits[j].x != 0) ||
                !linux_s3_read(address + 0x50, portraits[j].gates, sizeof portraits[j].gates))
                return;
            portraits[j].address = address;
            break;
        }
    }
    for (size_t i = 0; i < count; i++) if (!portraits[i].address) return;

    int changed = 0;
    for (size_t i = 0; i < count; i++) {
        uintptr_t address = portraits[i].address;
        uint8_t visible = i == selected;
        int32_t x = visible ? 0 : CLASSIC_HOME_HIDDEN_X;
        if (portraits[i].x != x) {
            memcpy((void *)(address + 0x70), &x, sizeof x);
            ((void (*)(uintptr_t))portraits[i].reflow)(address);
            changed = 1;
        }
        if (portraits[i].gates[0] != visible || portraits[i].gates[1] != visible) {
            uint8_t gates[] = {visible, visible};
            memcpy((void *)(address + 0x50), gates, sizeof gates);
            changed = 1;
        }
    }
    if (changed) {
        void dm_linux_menu_scene_changed(void);
        dm_linux_menu_scene_changed();
        if (classic_home_diagnostics)
            LOG("LINUX_CLASSIC_HOME_PREVIEW class=%d visible=%d", selected < count ? selected : -1, selected < count);
    }
}

static void classic_home_patch(uint8_t *site, const void *data, size_t length, size_t page_size) {
    void *page = (void *)((uintptr_t)site & ~(page_size - 1));
    if (mprotect(page, page_size, PROT_READ | PROT_WRITE)) die("classic home patch write protection");
    memcpy(site, data, length);
    __builtin___clear_cache((char *)site, (char *)site + length);
    if (mprotect(page, page_size, PROT_READ | PROT_EXEC)) die("classic home patch execute protection");
}

static void dm_d2r_classic_home_install(module_t *main) {
    const char *enabled = getenv("DM_LINUX_CLASSIC_HOME_PREVIEW");
    if (!enabled || strcmp(enabled, "1") || strcmp(main->name, "main")) return;
    static const struct { uint32_t site, original, after; } calls[] = {
        {0x808844, 0x940012ba, 0xb94adec8},
        {0x80f128, 0x97fff881, 0xaa1303e0},
        {0x810e8c, 0x97fff128, 0xaa1303e0},
        {0x81481c, 0x97ffe2c4, 0xaa1303e0},
    };
    static const uint32_t entry[] = {0xa9ba6ffc, 0xa90167fa, 0xa9025ff8, 0xa90357f6};
    static const uint32_t class_load[] = {0x39449282, 0x39448280, 0x53083109};
    static const uint8_t empty[16];
    const uint32_t stub_offset = 0x1b787c0; /* Separate from the DT1 and CASC stubs. */
    size_t page = (size_t)sysconf(_SC_PAGESIZE);
    if (strcmp(main->build_id, DM_NATIVE_HD_BUILD) || main->text_end != DM_NATIVE_HD_TEXT_END ||
        main->ro_off != DM_NATIVE_HD_RO || main->size < main->ro_off ||
        page < 4096 || page > 65536 || (page & (page - 1)) ||
        memcmp(main->base + 0x80d32c, entry, sizeof entry) ||
        memcmp(main->base + 0x80d748, class_load, sizeof class_load) ||
        memcmp(main->base + stub_offset, empty, sizeof empty))
        die("classic homepage preview requires the reviewed 94012 character-card update");
    for (size_t i = 0; i < sizeof calls / sizeof *calls; i++) {
        uint32_t words[3];
        memcpy(words, main->base + calls[i].site - 4, sizeof words);
        if (words[0] != 0xaa1303e0 || words[1] != calls[i].original || words[2] != calls[i].after)
            die("classic homepage preview character-card call changed at main+%#x", calls[i].site);
    }

    const struct { uint32_t load, branch; uintptr_t address; } stub = {
        0x58000050, 0xd61f0200, (uintptr_t)classic_home_update,
    };
    classic_home_main = (uintptr_t)main->base;
    const char *diagnostics = getenv("D2R_DIAGNOSTICS");
    classic_home_diagnostics = diagnostics && !strcmp(diagnostics, "1");
    classic_home_patch(main->base + stub_offset, &stub, sizeof stub, page);
    for (size_t i = 0; i < sizeof calls / sizeof *calls; i++) {
        uint32_t branch = 0x94000000 | (stub_offset - calls[i].site) / 4;
        classic_home_patch(main->base + calls[i].site, &branch, sizeof branch, page);
    }
}
