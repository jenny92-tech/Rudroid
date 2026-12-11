// INPUT: Synthetic BC1/ASTC storage and an explicit Linux Vulkan surface.
// OUTPUT: GPU pixels/blocks for equal writes, changed bytes and GPU ownership.
// POS: Production upload/baseline regression; no game assets or guest execution.
#include "../../host/hle.h"
#undef die
#include "../../gfx/nvn/nvn_vk.c"
#include "../memory_guard.h"
static SDL_Window *probe_window;
void crash_thread_init(void);
void *dm_android_native_window(void){return probe_window;}
void dm_android_front_presented(uint64_t frame){(void)frame;}
double front_display_refresh(char *name,size_t size){snprintf(name,size,"Compressed upload fixture");return 60;}
void dm_host_shutdown(const char *why){fprintf(stderr,"Unexpected shutdown: %s\n",why);_exit(2);}
void dm_shot_written(const char *path,int ok){(void)path;(void)ok;}
static unsigned checks;
#define REQUIRE(x) do{checks++;if(!(x)){fprintf(stderr,"COMPRESSED_UPLOAD_FAIL line=%d expression=%s\n",__LINE__,#x);abort();}}while(0)
static tex_t source(uint8_t *memory,unsigned format,unsigned size,uint64_t serial){
    tex_t t={.d={.target=NVN_TEXTURE_TARGET_2D,.format=(int)format,.width=size,.height=size,.depth=1,.levels=1},.mem=memory,.serial=serial};
    nvn_tex_layout(&t.d,&t.L);REQUIRE(t.L.size&&t.L.size<=32768);return t;
}
static void bc1(uint8_t linear[32],uint16_t color){
    memset(linear,0,32);for(unsigned b=0;b<4;b++){linear[b*8]=(uint8_t)color;linear[b*8+1]=(uint8_t)(color>>8);}
}
static void write_blocks(tex_t *t,const uint8_t *linear,unsigned row){
    dm_guest_write_prepare(t->mem,t->L.size);REQUIRE(!nvn_swizzle(&t->d,0,0,linear,row,t->mem));
}
static VTexture *read_image(tex_t *source,uint8_t *out,size_t bytes){
    mtl_sub_begin();VTexture *t=texture_get(source,1);all_barrier();texture_transition(t,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    VBuffer b=buffer_create_kind(bytes,VK_BUFFER_USAGE_TRANSFER_DST_BIT,1,DM_VK_MEMORY_READBACK);
    VkBufferImageCopy copy={.imageSubresource={VK_IMAGE_ASPECT_COLOR_BIT,0,0,1},.imageExtent={source->d.width,source->d.height,1}};
    vkCmdCopyImageToBuffer(S.command,t->image,t->layout,b.b,1,&copy);S.submission_cpu_readback=1;mtl_sub_commit();
    memcpy(out,b.map,bytes);buffer_free(&b);return t;
}
/* The same BC1 image must survive admission, replacement, and exhaustion
 * of the raw budget. Read back every decoded GPU pixel after each upload. */
static void baseline_budget_pixels(uint8_t *memory) {
    tex_t image=source(memory,NVN_FORMAT_RGB_DXT1,64,4);
    uint8_t blocks[2048],pixels[64*64*4];
    G.raw_baseline_budget=image.L.size;
    for(unsigned pass=0;pass<2;pass++){
        uint16_t color=pass?0x07e0:0xf800;
        for(unsigned i=0;i<sizeof blocks;i+=32)bc1(blocks+i,color);
        write_blocks(&image,blocks,128);
        VTexture *t=read_image(&image,pixels,sizeof pixels);
        REQUIRE(!G.raw_baseline_budget&&t->cpu_snapshot_raw_size==image.L.size);
        REQUIRE(pass?t->cpu_snapshot_size<image.L.size:t->cpu_snapshot_size==image.L.size);
        for(unsigned i=0;i<64*64;i++){
            REQUIRE(pixels[i*4]==(pass?0:255)&&pixels[i*4+1]==(pass?255:0)&&
                pixels[i*4+2]==0&&pixels[i*4+3]==255);
        }
    }
}
/* A native upload, a live decoded fallback, and later CPU modification all
 * go through the same admission as game texture descriptors. */
static void native_bc_upload_and_fallback(uint8_t *memory) {
    TSlot slot={.texture=source(memory,NVN_FORMAT_RGB_DXT1,8,13)};
    uint8_t red[32],green[32],pixels[8*8*4];
    bc1(red,0xf800);bc1(green,0x07e0);
    write_blocks(&slot.texture,red,16);
    mtl_sub_begin();
    VTexture *t=slot_texture(&slot,1);
    REQUIRE(t->format==VK_FORMAT_BC1_RGB_UNORM_BLOCK&&t->cpu_owned&&t->cpu_snapshot);
    VkImage compressed=t->image;
    VBuffer raw=buffer_create_kind(sizeof(red),VK_BUFFER_USAGE_TRANSFER_DST_BIT,1,DM_VK_MEMORY_READBACK);
    texture_transition(t,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    VkBufferImageCopy copy={.imageSubresource={VK_IMAGE_ASPECT_COLOR_BIT,0,0,1},.imageExtent={8,8,1}};
    vkCmdCopyImageToBuffer(S.command,t->image,t->layout,raw.b,1,&copy);
    S.submission_cpu_readback=1;
    mtl_sub_commit();
    REQUIRE(!memcmp(raw.map,red,sizeof(red)));
    buffer_free(&raw);

    /* A pending CPU write must not enter an existing GPU image when an
     * operation asks only for the already-resident texture. */
    write_blocks(&slot.texture,green,16);
    mtl_sub_begin();
    t=texture_get(&slot.texture,0);
    REQUIRE(t->format==VK_FORMAT_R8G8B8A8_UNORM&&t->before_storage==compressed&&t->cpu_owned);
    VBuffer decoded=buffer_create_kind(sizeof(pixels),VK_BUFFER_USAGE_TRANSFER_DST_BIT,1,DM_VK_MEMORY_READBACK);
    texture_transition(t,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    vkCmdCopyImageToBuffer(S.command,t->image,t->layout,decoded.b,1,&copy);
    S.submission_cpu_readback=1;
    mtl_sub_commit();
    REQUIRE(((const uint8_t *)decoded.map)[0]==255&&((const uint8_t *)decoded.map)[1]==0);
    buffer_free(&decoded);
    REQUIRE(read_image(&slot.texture,pixels,sizeof(pixels))==t);
    for(unsigned i=0;i<64;i++)
        REQUIRE(pixels[i*4]==0&&pixels[i*4+1]==255&&pixels[i*4+2]==0&&pixels[i*4+3]==255);
    REQUIRE(G.native_bc_uploads==1&&G.native_bc_bytes==sizeof(red)&&G.native_bc_fallbacks==1);
    mtl_tex_release(&slot.texture);
    fprintf(stderr,"NATIVE_BC_GPU_OK raw_block_roundtrip=1 fallback_preserves_old_bytes=1 dirty_update=1\n");
}

static void native_unorm_clear_pixels(uint8_t *memory) {
    tex_t image=source(memory,NVN_FORMAT_RG8,8,10);
    p_clear_tex clear={.tex=&image,.is_uint=1,.mask=15,.r={.width=8,.height=8,.depth=1},.c.u={0,3,0,0}};
    native_unorm_clear=1;
    mtl_sub_begin();clear_tex(&clear);REQUIRE(!S.ntemporary);mtl_sub_commit();
    uint8_t pixels[8*8*2];read_image(&image,pixels,sizeof pixels);
    for(unsigned i=0;i<sizeof pixels;i+=2)REQUIRE(pixels[i]==0&&pixels[i+1]==255);
    mtl_tex_release(&image);
}
#if defined(DM_LINUX_GAME_94012)
static void deferred_terrain_pixels(void) {
    tex_t terrain={.d={.target=NVN_TEXTURE_TARGET_2D,.format=NVN_FORMAT_RGBA8,
        .width=1792,.height=1792,.depth=1,.levels=2},.serial=11};
    nvn_tex_layout(&terrain.d,&terrain.L);REQUIRE(terrain_atlas(&terrain));
    tex_t unused=terrain;unused.serial=12;
    p_clear_tex clear={.tex=&terrain,.is_uint=1,.mask=15,.r={.width=1792,.height=1792,.depth=1},.c.u={3,1,0,0}};
    initial_color_clear.terrain=1;
    uint64_t bytes=memory_stats.bytes[DM_VK_MEMORY_TEXTURE];
    mtl_sub_begin();clear_tex(&clear);clear.c.u[0]=0;clear.c.u[3]=255;clear_tex(&clear);
    clear.tex=&unused;clear_tex(&clear);mtl_sub_commit();
    REQUIRE(memory_stats.bytes[DM_VK_MEMORY_TEXTURE]==bytes);
    REQUIRE(initial_color_clear.deferred==3&&initial_color_clear.materialized==0);
    mtl_tex_release(&unused);REQUIRE(initial_color_clear.discarded==1&&!initial_clear_slot(12,0));
    mtl_sub_begin();VTexture *t=texture_get(&terrain,1);
    REQUIRE(initial_color_clear.materialized==1&&t->version==3&&!t->cpu_owned);
    all_barrier();texture_transition(t,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    VBuffer read=buffer_create_kind(16,VK_BUFFER_USAGE_TRANSFER_DST_BIT,1,DM_VK_MEMORY_READBACK);
    VkBufferImageCopy region={.imageSubresource={VK_IMAGE_ASPECT_COLOR_BIT,0,0,1},
        .imageOffset={1790,1790,0},.imageExtent={2,2,1}};
    vkCmdCopyImageToBuffer(S.command,t->image,t->layout,read.b,1,&region);S.submission_cpu_readback=1;
    mtl_sub_commit();
    const uint8_t expected[]={0,255,0,255,0,255,0,255,0,255,0,255,0,255,0,255};
    REQUIRE(!memcmp(read.map,expected,sizeof expected));
    buffer_free(&read);mtl_tex_release(&terrain);
    REQUIRE(!initial_clear_slot(terrain.serial,0)&&memory_stats.bytes[DM_VK_MEMORY_TEXTURE]==bytes);
}
#endif
static void deferred_initial_pixels(unsigned format) {
    int integer=format==NVN_FORMAT_R8UI;
    unsigned channels=integer?1:2;
    tex_t atlas={.d={.target=NVN_TEXTURE_TARGET_2D,.format=format,
        .width=2048,.height=2048,.depth=1,.levels=1},.serial=14};
    nvn_tex_layout(&atlas.d,&atlas.L);
    tex_t unused=atlas;unused.serial=15;unused.d.format=NVN_FORMAT_R8;
    nvn_tex_layout(&unused.d,&unused.L);
    p_clear_tex clear={.tex=&atlas,.is_uint=1,.mask=15,.r={.width=2048,.height=2048,.depth=1},.c.u={300,7}};
    uint64_t bytes=memory_stats.bytes[DM_VK_MEMORY_TEXTURE];
    uint64_t deferred=initial_color_clear.deferred,materialized=initial_color_clear.materialized;
    initial_color_clear.large_color=1;
    mtl_sub_begin();clear_tex(&clear);clear.c.u[0]=73;clear.c.u[1]=0;clear_tex(&clear);
    clear.tex=&unused;clear_tex(&clear);mtl_sub_commit();
    REQUIRE(initial_color_clear.deferred==deferred+3&&memory_stats.bytes[DM_VK_MEMORY_TEXTURE]==bytes);
    mtl_tex_release(&unused);REQUIRE(!initial_clear_slot(unused.serial,0));
    mtl_sub_begin();VTexture *t=texture_get(&atlas,1);
    REQUIRE(initial_color_clear.materialized==materialized+1&&t->version==3&&!t->cpu_owned);
    VBuffer read=buffer_create_kind(8,VK_BUFFER_USAGE_TRANSFER_DST_BIT,1,DM_VK_MEMORY_READBACK);
    texture_transition(t,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    VkBufferImageCopy region={.imageSubresource={VK_IMAGE_ASPECT_COLOR_BIT,0,0,1},
        .imageOffset={2046,2046,0},.imageExtent={2,2,1}};
    vkCmdCopyImageToBuffer(S.command,t->image,t->layout,read.b,1,&region);S.submission_cpu_readback=1;
    mtl_sub_commit();
    const uint8_t expected[]={255,0,255,0,255,0,255,0};
    if(integer)for(unsigned i=0;i<4;i++)REQUIRE(read.map[i]==73);
    else REQUIRE(!memcmp(read.map,expected,4*channels));
    buffer_free(&read);mtl_tex_release(&atlas);
    REQUIRE(memory_stats.bytes[DM_VK_MEMORY_TEXTURE]==bytes);
}
static void unorm_upload_pixels(uint8_t *memory) {
    tex_t image=source(memory,NVN_FORMAT_R8,65,16);
    uint8_t expected[65*65],actual[sizeof expected];
    for(unsigned i=0;i<sizeof expected;i++)expected[i]=(uint8_t)(i*13+5);
    uint64_t direct=G.profile_temp_bytes[TEMP_TEXTURE_UPLOAD];
    write_blocks(&image,expected,65);
    read_image(&image,actual,sizeof actual);
    REQUIRE(!memcmp(expected,actual,sizeof expected));
    REQUIRE(G.profile_temp_bytes[TEMP_TEXTURE_UPLOAD]==direct+(direct_texture_staging?sizeof expected:0));
    mtl_tex_release(&image);
}
int main(int argc,char **argv){
    REQUIRE(argc==2);unsetenv("DM_LINUX_SHARED_POOLS");unsetenv("DM_LINUX_POOL_WINDOWS");unsetenv("DM_LINUX_SHARED_ASYNC");
    REQUIRE(getenv("DM_LINUX_SNAPSHOT_CACHE"));setenv("DM_PROFILE_DETAIL","1",1);setenv("DM_DISABLE_ASYNC_COMMIT","1",1);
    dm_linux_memory_guard_init();crash_thread_init();REQUIRE(!SDL_Init(SDL_INIT_VIDEO|SDL_INIT_EVENTS));
    probe_window=SDL_CreateWindow("Compressed upload bytes",SDL_WINDOWPOS_UNDEFINED,SDL_WINDOWPOS_UNDEFINED,64,64,SDL_WINDOW_SHOWN|(dm_linux_vulkan_private_requested()?0:SDL_WINDOW_VULKAN));
    REQUIRE(probe_window&&dm_linux_vulkan_bind_window(probe_window));dm_vk_set_window(probe_window);mtl_init();
    uint8_t *memory=mmap(NULL,131072,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS,-1,0);REQUIRE(memory!=MAP_FAILED);
    nvn_dirty_add_range(memory,131072);mtl_pool_add_flags(memory,131072,0);
    tex_t a=source(memory,NVN_FORMAT_RGB_DXT1,8,1),b=source(memory+32768,NVN_FORMAT_RGB_DXT1,8,2);
    uint8_t linear[32],actual[256];bc1(linear,0xf800);write_blocks(&a,linear,16);
    VTexture *t=read_image(&a,actual,sizeof actual);
    /* BC1 endpoint0 is independently expected as exact RGB565 red. */
    for(unsigned i=0;i<64;i++)REQUIRE(actual[i*4]==255&&actual[i*4+1]==0&&actual[i*4+2]==0&&actual[i*4+3]==255);
    REQUIRE(t->cpu_owned&&t->cpu_snapshot_mapped);uint8_t *baseline=t->cpu_snapshot;
    uint64_t uploads=G.uploads,version=t->version,skips=G.profile_compressed_same_uploads;
    write_blocks(&a,linear,16);REQUIRE(nvn_dirty_since(a.mem,a.L.size,t->upload_stamp));
    REQUIRE(read_image(&a,actual,sizeof actual)==t);REQUIRE(G.uploads==uploads&&t->version==version&&t->cpu_snapshot==baseline);
    REQUIRE(G.profile_compressed_same_uploads==skips+1);
    for(unsigned i=0;i<64;i++)REQUIRE(actual[i*4]==255&&actual[i*4+1]==0&&actual[i*4+2]==0&&actual[i*4+3]==255);
    /* A genuine change must replace the full CPU-owned image. */
    bc1(linear,0x07e0);write_blocks(&a,linear,16);read_image(&a,actual,sizeof actual);REQUIRE(G.uploads==uploads+1&&t->version>version);
    for(unsigned i=0;i<64;i++)REQUIRE(actual[i*4]==0&&actual[i*4+1]==255&&actual[i*4+2]==0&&actual[i*4+3]==255);
    uint8_t blue[32];bc1(blue,0x001f);write_blocks(&b,blue,16);
    mtl_sub_begin();p_copy_t2t copy={.src=&b,.dst=&a,.sr={.width=8,.height=8,.depth=1},.dr={.width=8,.height=8,.depth=1}};
    copy_t2t(&copy);mtl_sub_commit();REQUIRE(!t->cpu_owned);skips=G.profile_compressed_same_uploads;
    /* Equal CPU bytes must not reset a subsequently GPU-written image. */
    write_blocks(&a,linear,16);read_image(&a,actual,sizeof actual);REQUIRE(G.profile_compressed_same_uploads==skips);
    for(unsigned i=0;i<64;i++)REQUIRE(actual[i*4]==0&&actual[i*4+1]==0&&actual[i*4+2]==255&&actual[i*4+3]==255);
    /* The existing mixed-owner path updates changed blocks and retains blue
     * GPU pixels everywhere the original CPU green blocks are unchanged. */
    linear[0]=0;linear[1]=0xf8;write_blocks(&a,linear,16);read_image(&a,actual,sizeof actual);
    for(unsigned y=0;y<8;y++)for(unsigned x=0;x<8;x++){
        unsigned at=(y*8+x)*4;int red=x<4&&y<4;
        REQUIRE(actual[at]==(red?255:0)&&actual[at+1]==0&&actual[at+2]==(red?0:255)&&actual[at+3]==255);
    }
    /* Native ASTC copies retain exact compressed blocks; this is not an ASTC
     * shader/decode pixel claim. The void-extent block encodes opaque red. */
    tex_t astc=source(memory+65536,0x79,4,3);uint8_t block[16]={0xfc,0xfd,0xff,0xff,0xff,0xff,0xff,0xff,0xff,0xff,0,0,0,0,0xff,0xff},raw[16];
    REQUIRE(native_astc(astc.d.format));write_blocks(&astc,block,16);VTexture *at=read_image(&astc,raw,sizeof raw);REQUIRE(!memcmp(raw,block,16));
    uploads=G.uploads;version=at->version;baseline=at->cpu_snapshot;skips=G.profile_compressed_same_uploads;
    write_blocks(&astc,block,16);read_image(&astc,raw,sizeof raw);REQUIRE(!memcmp(raw,block,16)&&G.uploads==uploads&&at->version==version&&at->cpu_snapshot==baseline&&G.profile_compressed_same_uploads==skips+1);
    block[8]=0;block[9]=0;block[10]=0xff;block[11]=0xff;write_blocks(&astc,block,16);read_image(&astc,raw,sizeof raw);REQUIRE(!memcmp(raw,block,16)&&G.uploads==uploads+1);
    baseline_budget_pixels(memory+98304);
    if(G.native_bc)native_bc_upload_and_fallback(memory);
    native_unorm_clear_pixels(memory);
    fprintf(stderr,"NATIVE_UNORM_CLEAR_GPU_OK staging_buffers=0 exact_rg_readback=1\n");
#if defined(DM_LINUX_GAME_94012)
    deferred_terrain_pixels();
    fprintf(stderr,"TERRAIN_INITIAL_CLEAR_GPU_OK untouched_allocation=0 released_unread=1 exact_rgba_readback=1\n");
#endif
    deferred_initial_pixels(NVN_FORMAT_RG8);
    deferred_initial_pixels(NVN_FORMAT_R8UI);
    unorm_upload_pixels(memory+114688);
    fprintf(stderr,"INITIAL_COLOR_CLEAR_GPU_OK exact_rg_readback=1 exact_r8ui_readback=1 direct_texture_staging=%d tail_upload_readback=1\n",direct_texture_staging);
    mtl_finish();mtl_pool_del(memory);nvn_dirty_remove_range(memory);REQUIRE(!munmap(memory,131072));
    FILE *out=fopen(argv[1],"w");REQUIRE(out);fprintf(out,"{\"passed\":true,\"checks\":%u,\"native_bc\":%s,\"bc1_gpu_pixels\":true,\"unchanged_cpu_write\":true,\"changed_cpu_bytes\":true,\"gpu_written_image_preserved\":true,\"partial_cpu_change_preserves_gpu_pixels\":true,\"file_backed_baseline\":true,\"native_astc_block_roundtrip\":true,\"game_executed\":false}\n",checks,G.native_bc?"true":"false");REQUIRE(!fclose(out));
    SDL_DestroyWindow(probe_window);SDL_Quit();return 0;
}
