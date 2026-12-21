// INPUT: Deterministic BC/ASTC blocks, including sparse edits and edge mips.
// OUTPUT: Bit-exact partial decode/copy checks against independent full decodes.
// POS: Host-only regression; no graphics driver, guest image or device required.
#include "../../gfx/nvn/nvn_compressed_update.h"
#include "../../gfx/tex/nvn_bcdec.h"
#include <stdio.h>

static unsigned checks;
#define CHECK(x) do {checks++;if(!(x)){fprintf(stderr,"compressed update failed line %d: %s\n",__LINE__,#x);exit(1);}} while(0)
static uint32_t rng=0x92ea71;
static uint8_t byte(void){rng^=rng<<13;rng^=rng>>17;rng^=rng<<5;return (uint8_t)rng;}
static unsigned bpb(unsigned f){return f==0x41||f==0x42||f==0x45||f==0x46||f==0x49||f==0x4a?8:16;}

static void decoded_case(unsigned fmt,unsigned w,unsigned h,unsigned depth,unsigned pattern){
    uint32_t pf;int pixel;
    CHECK(nvn_bc_unpacked(fmt,&pf,&pixel));
    unsigned bb=bpb(fmt),columns=(w+3)/4,rows=(h+3)/4;
    size_t n=(size_t)columns*rows*depth*bb,plane=(size_t)w*h*pixel,total=plane*depth;
    uint8_t *old=malloc(n),*next=malloc(n),*full=malloc(total),*gpu=malloc(total),*want=malloc(total);
    CHECK(old&&next&&full&&gpu&&want);
    for(size_t i=0;i<n;i++)old[i]=byte();
    memcpy(next,old,n);
    for(size_t b=0;b<n/bb;b++)if(pattern==1||(pattern==2&&b%7==0)||(pattern==3&&b==n/bb-1))next[b*bb]^=0x5b;
    for(unsigned z=0;z<depth;z++)CHECK(!nvn_bc_decode(fmt,next+(size_t)z*columns*rows*bb,(size_t)columns*bb,w,h,full+z*plane,(size_t)w*pixel));
    /* Distinct GPU-authored contents must survive in every untouched block. */
    for(size_t i=0;i<total;i++)gpu[i]=want[i]=(uint8_t)(0xa5^(i*13));
    for(unsigned z=0;z<depth;z++)for(unsigned y=0;y<h;y++)for(unsigned x=0;x<w;x++){
        size_t b=((size_t)z*rows+y/4)*columns+x/4,p=((size_t)z*w*h+(size_t)y*w+x)*pixel;
        if(memcmp(old+b*bb,next+b*bb,bb))memcpy(want+p,full+p,pixel);
    }
    NvnCompressedPlan plan;CHECK(!nvn_compressed_plan(old,next,n,w,h,depth,4,4,bb,(unsigned)pixel,&plan));
    uint8_t *upload=malloc(plan.bytes+32);CHECK(upload);memset(upload,0xcc,plan.bytes+32);
    size_t covered=0,changed=0;
    for(size_t b=0;b<n/bb;b++)changed+=memcmp(old+b*bb,next+b*bb,bb)!=0;
    for(unsigned i=0;i<plan.count;i++){
        NvnCompressedRegion r=plan.regions[i];
        CHECK(r.x%4==0&&r.y%4==0&&r.z<depth&&r.x+r.width<=w&&r.y+r.height<=h);
        CHECK(r.offset%4==0&&r.offset+((size_t)r.width*r.height*pixel)<=plan.bytes);
        covered+=(r.width+3)/4;
        size_t at=(((size_t)r.z*rows+r.y/4)*columns+r.x/4)*bb;
        CHECK(!nvn_bc_decode(fmt,next+at,(size_t)columns*bb,r.width,r.height,upload+r.offset,(size_t)r.width*pixel));
        for(unsigned y=0;y<r.height;y++)memcpy(gpu+((size_t)r.z*w*h+(size_t)(r.y+y)*w+r.x)*pixel,
            upload+r.offset+(size_t)y*r.width*pixel,(size_t)r.width*pixel);
    }
    CHECK(covered==changed);
    CHECK(!memcmp(gpu,want,total));
    for(unsigned i=0;i<32;i++)CHECK(upload[plan.bytes+i]==0xcc);
    if(pattern==0)CHECK(!plan.count&&!plan.bytes&&!plan.regions);
    free(upload);free(plan.regions);free(old);free(next);free(full);free(gpu);free(want);
}

static void native_case(unsigned bw,unsigned bh,unsigned w,unsigned h,unsigned depth){
    unsigned cols=(w+bw-1)/bw,rows=(h+bh-1)/bh;
    size_t n=(size_t)cols*rows*depth*16;
    uint8_t *old=malloc(n),*next=malloc(n),*gpu=malloc(n),*want=malloc(n);CHECK(old&&next&&gpu&&want);
    for(size_t i=0;i<n;i++)old[i]=byte();
    memcpy(next,old,n);memset(gpu,0x6b,n);memset(want,0x6b,n);
    for(size_t b=0;b<n/16;b++)if(b%3==0||b==n/16-1){next[b*16]^=0x71;memcpy(want+b*16,next+b*16,16);}
    NvnCompressedPlan plan;CHECK(!nvn_compressed_plan(old,next,n,w,h,depth,bw,bh,16,0,&plan));
    uint8_t *upload=malloc(plan.bytes+16);CHECK(upload);memset(upload,0xab,plan.bytes+16);
    for(unsigned i=0;i<plan.count;i++){
        NvnCompressedRegion r=plan.regions[i];size_t bytes=(size_t)((r.width+bw-1)/bw)*16;
        CHECK(r.offset%16==0&&r.offset+bytes<=plan.bytes&&r.height<=bh);
        size_t at=(((size_t)r.z*rows+r.y/bh)*cols+r.x/bw)*16;
        memcpy(upload+r.offset,next+at,bytes);memcpy(gpu+at,upload+r.offset,bytes);
    }
    CHECK(!memcmp(gpu,want,n));
    for(unsigned i=0;i<16;i++)CHECK(upload[plan.bytes+i]==0xab);
    free(plan.regions);free(upload);free(old);free(next);free(gpu);free(want);
}

static void decode_channel_semantics(void) {
    const uint8_t bc1[] = {0, 0, 255, 255, 255, 255, 255, 255};
    uint8_t rgba[4 * 4 * 4];
    CHECK(!nvn_bc_decode(0x41, bc1, sizeof(bc1), 4, 4, rgba, 16));
    for (unsigned i = 0; i < 16; ++i)
        CHECK(rgba[i * 4] == 0 && rgba[i * 4 + 1] == 0 &&
              rgba[i * 4 + 2] == 0 && rgba[i * 4 + 3] == 255);
    CHECK(!nvn_bc_decode(0x42, bc1, sizeof(bc1), 4, 4, rgba, 16));
    for (unsigned i = 0; i < sizeof(rgba); ++i) CHECK(rgba[i] == 0);

    /* Palette index zero selects a negative endpoint. -128 clamps to -127. */
    const uint8_t rgtc[16] = {0x80, 0x40, [8] = 0xc0, [9] = 0x20};
    uint8_t colors[4 * 4 * 2];
    CHECK(!nvn_bc_decode(0x4a, rgtc, 8, 4, 4, colors, 4));
    for (unsigned i = 0; i < 16; ++i) CHECK(colors[i] == 0x81);
    CHECK(!nvn_bc_decode(0x4c, rgtc, sizeof(rgtc), 4, 4, colors, 8));
    for (unsigned i = 0; i < 16; ++i)
        CHECK(colors[2 * i] == 0x81 && colors[2 * i + 1] == 0xc0);
}

static void decode_bptc_modes(void) {
    /* Mode 11 stores absolute RGB endpoints. All selectors are zero.
     * Endpoint 0 has the ten-bit values 512, 511, 1023: the signed path
     * sees -512, +511, -1. Check the half bits, not another decoder call. */
    const uint8_t mode11[16] = {0x03, 0xc0, 0xff, 0xfe, 0x07};
    const uint16_t expected[][4] = {
        {0xfbff, 0x7bff, 0x805d, 0x3c00}, {0x3e0f, 0x3df0, 0x7bff, 0x3c00},
    };
    const uint8_t bc6_modes[] = {0,1,2,6,10,14,18,22,26,30,3,7,11,15,19,23,27,31};
    for (unsigned sign = 0; sign < 2; ++sign) {
        uint16_t out[16 * 4];
        CHECK(!nvn_bc_decode(0x4f + sign, mode11, 16, 4, 4, (uint8_t *)out, 32));
        for (unsigned i = 0; i < 16; ++i)
            CHECK(!memcmp(out + i * 4, expected[sign], 8));
        /* Includes the four reserved encodings. A zero RGB result still
         * needs an opaque alpha when expanded to the RGBA16F carrier. */
        for (unsigned m = 0; m < sizeof(bc6_modes); ++m) {
            uint8_t input[16] = {bc6_modes[m]};
            CHECK(!nvn_bc_decode(0x4f + sign, input, 16, 4, 4, (uint8_t *)out, 32));
            for (unsigned i = 0; i < 64; ++i)
                CHECK(out[i] == (i % 4 == 3 ? 0x3c00 : 0));
        }
    }
    for (unsigned mode = 0; mode <= 8; ++mode) {
        /* Modes 0..3 omit alpha. Invalid mode (all zeros) is transparent. */
        uint8_t input[16] = {(uint8_t)(1u << mode)}, out[64];
        for (unsigned f = 0x4d; f <= 0x4e; ++f) {
            memset(out, 0x5a, sizeof(out));
            CHECK(!nvn_bc_decode(f, input, 16, 4, 4, out, 16));
            for (unsigned i = 0; i < 64; ++i)
                CHECK(out[i] == (i % 4 == 3 && mode < 4 ? 255 : 0));
        }
    }
}

static void decode_byte_pitches(void) {
    /* A subregion need not begin on a uint32_t boundary. Padding bytes
     * belong to the caller, including those beside the final partial block. */
    for (unsigned f = 0x41; f <= 0x50; ++f) {
        uint32_t pf;
        int pixel;
        CHECK(nvn_bc_unpacked(f, &pf, &pixel));
        size_t row = 2 * bpb(f), stride = 7 * pixel;
        uint8_t packed[64], src[70], tight[7 * 5 * 8], dst[5 * 57 + 2], want[sizeof(dst)];
        for (size_t i = 0; i < 2 * row; ++i) packed[i] = byte();
        memset(dst, 0x5c, sizeof(dst));
        memcpy(want, dst, sizeof(dst));
        for (unsigned y = 0; y < 2; ++y) memcpy(src + 1 + y * (row + 1), packed + y * row, row);
        CHECK(!nvn_bc_decode(f, packed, row, 7, 5, tight, stride));
        for (unsigned y = 0; y < 5; ++y) memcpy(want + 1 + y * (stride + 1), tight + y * stride, stride);
        CHECK(!nvn_bc_decode(f, src + 1, row + 1, 7, 5, dst + 1, stride + 1));
        CHECK(!memcmp(want, dst, sizeof(dst)));
        CHECK(nvn_bc_decode(f, packed, row - 1, 7, 5, dst, stride));
        CHECK(nvn_bc_decode(f, packed, row, 7, 5, dst, stride - 1));
        CHECK(nvn_bc_decode(f, packed, SIZE_MAX, 7, 5, dst, stride));
        CHECK(nvn_bc_decode(f, packed, row, 7, 5, dst, SIZE_MAX));
        CHECK(nvn_bc_decode(f, packed, row, 0, 5, dst, stride));
        CHECK(nvn_bc_decode(f, packed, row, 7, 0, dst, stride));
        CHECK(nvn_bc_decode(f, NULL, row, 7, 5, dst, stride));
        CHECK(nvn_bc_decode(f, packed, row, 7, 5, NULL, stride));
        CHECK(!memcmp(want, dst, sizeof(dst)));
    }
}

int main(void){
    decode_channel_semantics();
    decode_bptc_modes();
    decode_byte_pitches();
    const unsigned sizes[][3]={{1,1,1},{3,2,3},{7,5,1},{17,13,6},{64,32,2},{256,256,1}};
    for(unsigned fmt=0x41;fmt<=0x50;fmt++)for(unsigned i=0;i<sizeof sizes/sizeof sizes[0];i++)for(unsigned p=0;p<4;p++)
        decoded_case(fmt,sizes[i][0],sizes[i][1],sizes[i][2],p);
    const unsigned geometry[][2]={{4,4},{5,4},{8,8},{12,12}};
    for(unsigned i=0;i<4;i++)for(unsigned j=0;j<6;j++)native_case(geometry[i][0],geometry[i][1],sizes[j][0],sizes[j][1],sizes[j][2]);
    uint8_t old[65536]={0},next[65536]={0};next[0]=1;NvnCompressedPlan plan;
    CHECK(!nvn_compressed_plan(old,next,sizeof old,256,256,1,4,4,16,4,&plan));CHECK(plan.count==1&&plan.bytes==64);free(plan.regions);
    CHECK(!nvn_compressed_plan(old,next,sizeof old,256,256,1,4,4,16,8,&plan));CHECK(plan.bytes==128);free(plan.regions);
    CHECK(!nvn_compressed_plan(old,next,16384,256,256,1,8,8,16,0,&plan));CHECK(plan.bytes==16);free(plan.regions);
    CHECK(nvn_compressed_plan(old,next,15,1,1,1,4,4,16,4,&plan));
    CHECK(nvn_compressed_plan(old,next,16,0,1,1,4,4,16,4,&plan));
    CHECK(nvn_compressed_plan(NULL,next,16,1,1,1,4,4,16,4,&plan));
    CHECK(nvn_compressed_plan(old,next,16,1,1,1,4,4,16,3,&plan));
    CHECK(nvn_compressed_plan(old,next,16,UINT32_MAX,UINT32_MAX,UINT32_MAX,4,4,16,4,&plan));
    printf("COMPRESSED_UPDATE_OK checks=%u formats=16 native_geometry=4 sparse_RGBA8_bytes=64 sparse_RGBA16F_bytes=128 sparse_ASTC8_bytes=16\n",checks);
    return 0;
}
