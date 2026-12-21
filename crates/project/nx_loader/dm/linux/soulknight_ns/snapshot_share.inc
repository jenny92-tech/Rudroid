/* INPUT: Complete immutable ASTC baselines, owned by texture_snapshot_set.
 * OUTPUT: Bounded sharing while at least one texture still owns the bytes.
 * POS: Vulkan recorder and retirement both hold G.lock. Logical texture
 * versions, upload stamps, GPU images and deferred retirement stay independent. */
enum { SOUL_BASELINES=64 };
typedef struct {
    uint8_t *bytes;
    uint64_t raw_size,stored_size;
    uint32_t checksum,owners;
    int mapped;
} SoulBaseline;
static SoulBaseline soul_baselines[SOUL_BASELINES];

static SoulBaseline *soul_baseline_match(const uint8_t *raw,uint64_t size,uint32_t checksum) {
    for(unsigned i=0;i<SOUL_BASELINES;i++){
        SoulBaseline *b=&soul_baselines[i];
        if(!b->owners||b->raw_size!=size||b->checksum!=checksum)continue;
        /* The checksum only filters candidates. Never infer identity from it,
         * the texture descriptor, or the length of a compressed stream. */
        uint8_t *scratch=NULL;
        const uint8_t *view=nvn_vk_snapshot_open(b->bytes,b->stored_size,size,&scratch);
        int same=view&&!memcmp(view,raw,size);
        free(scratch);
        if(same){b->owners++;return b;}
    }
    return NULL;
}

static void soul_baseline_register(uint8_t *bytes,uint64_t raw_size,uint64_t stored_size,
        uint32_t checksum,int mapped) {
    for(unsigned i=0;i<SOUL_BASELINES;i++)if(!soul_baselines[i].owners){
        soul_baselines[i]=(SoulBaseline){bytes,raw_size,stored_size,checksum,1,mapped};
        break;
    }
    /* Full table: the ordinary private allocation belongs to this texture. */
}

static int soul_baseline_last(const uint8_t *bytes) {
    for(unsigned i=0;i<SOUL_BASELINES;i++){
        SoulBaseline *b=&soul_baselines[i];
        if(!b->owners||b->bytes!=bytes)continue;
        if(--b->owners)return 0;
        *b=(SoulBaseline){0};
        return 1;
    }
    return 1;
}
