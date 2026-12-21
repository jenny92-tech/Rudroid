#define KEY(k,v) const char *AMEDIAFORMAT_KEY_##k=v
KEY(AAC_PROFILE,"aac-profile"); KEY(CHANNEL_MASK,"channel-mask");
KEY(FLAC_COMPRESSION_LEVEL,"flac-compression-level"); KEY(IS_ADTS,"is-adts");
KEY(IS_AUTOSELECT,"is-autoselect"); KEY(IS_DEFAULT,"is-default");
KEY(IS_FORCED_SUBTITLE,"is-forced-subtitle"); KEY(I_FRAME_INTERVAL,"i-frame-interval");
KEY(LANGUAGE,"language"); KEY(MAX_HEIGHT,"max-height"); KEY(MAX_WIDTH,"max-width");
KEY(PUSH_BLANK_BUFFERS_ON_STOP,"push-blank-buffers-on-shutdown");
KEY(REPEAT_PREVIOUS_FRAME_AFTER,"repeat-previous-frame-after");
KEY(MIME,"mime"); KEY(WIDTH,"width"); KEY(HEIGHT,"height"); KEY(STRIDE,"stride");
KEY(SLICE_HEIGHT,"slice-height"); KEY(COLOR_FORMAT,"color-format");
KEY(COLOR_RANGE,"color-range"); KEY(COLOR_STANDARD,"color-standard");
KEY(SAMPLE_RATE,"sample-rate"); KEY(CHANNEL_COUNT,"channel-count");
KEY(DURATION,"durationUs"); KEY(FRAME_RATE,"frame-rate");
KEY(ENCODER_DELAY,"encoder-delay"); KEY(ROTATION,"rotation-degrees");
KEY(MAX_INPUT_SIZE,"max-input-size"); KEY(BIT_RATE,"bitrate"); KEY(PCM_ENCODING,"pcm-encoding");
#undef KEY
