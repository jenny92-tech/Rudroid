// Generated from MIT Rust proc_memory; see AGENTS.md and LICENSE.
// 64783868554f7f8846400c80ef6ab1b945a61cb6b429d4c0160d5cde3c8657a4  nx.rs
// 736fc273ce637ffbfa1633f5c65d771bdef3758fe0ef041feda237c42ab5ab9e  src/lib.rs
// a52c02669b5a952215f06c9ca8310916247579c232f657acb7326b8f7009f01c  emit.sh
	.file	"nx_meminfo.543ca281252e738a-cgu.0"
	.section	".text._ZN4core3ops8function5impls79_$LT$impl$u20$core..ops..function..FnMut$LT$A$GT$$u20$for$u20$$RF$mut$u20$F$GT$8call_mut17h9fbb989f2c22a40bE","ax",@progbits
	.globl	_ZN4core3ops8function5impls79_$LT$impl$u20$core..ops..function..FnMut$LT$A$GT$$u20$for$u20$$RF$mut$u20$F$GT$8call_mut17h9fbb989f2c22a40bE
	.p2align	2
	.type	_ZN4core3ops8function5impls79_$LT$impl$u20$core..ops..function..FnMut$LT$A$GT$$u20$for$u20$$RF$mut$u20$F$GT$8call_mut17h9fbb989f2c22a40bE,@function
_ZN4core3ops8function5impls79_$LT$impl$u20$core..ops..function..FnMut$LT$A$GT$$u20$for$u20$$RF$mut$u20$F$GT$8call_mut17h9fbb989f2c22a40bE:
	ldr	x8, [x1, #8]
	cmp	x8, #0
	cset	w0, ne
	ret
.Lfunc_end0:
	.size	_ZN4core3ops8function5impls79_$LT$impl$u20$core..ops..function..FnMut$LT$A$GT$$u20$for$u20$$RF$mut$u20$F$GT$8call_mut17h9fbb989f2c22a40bE, .Lfunc_end0-_ZN4core3ops8function5impls79_$LT$impl$u20$core..ops..function..FnMut$LT$A$GT$$u20$for$u20$$RF$mut$u20$F$GT$8call_mut17h9fbb989f2c22a40bE

	.section	".text._ZN4core5slice29_$LT$impl$u20$$u5b$T$u5d$$GT$9ends_with17hb9455df252512eddE","ax",@progbits
	.globl	_ZN4core5slice29_$LT$impl$u20$$u5b$T$u5d$$GT$9ends_with17hb9455df252512eddE
	.p2align	2
	.type	_ZN4core5slice29_$LT$impl$u20$$u5b$T$u5d$$GT$9ends_with17hb9455df252512eddE,@function
_ZN4core5slice29_$LT$impl$u20$$u5b$T$u5d$$GT$9ends_with17hb9455df252512eddE:
	subs	x8, x1, x3
	b.hs	.LBB1_2
	mov	w0, wzr
	ret
.LBB1_2:
	str	x30, [sp, #-16]!
	add	x1, x0, x8
	mov	x0, x2
	mov	x2, x3
	bl	bcmp
	cmp	w0, #0
	cset	w0, eq
	ldr	x30, [sp], #16
	ret
.Lfunc_end1:
	.size	_ZN4core5slice29_$LT$impl$u20$$u5b$T$u5d$$GT$9ends_with17hb9455df252512eddE, .Lfunc_end1-_ZN4core5slice29_$LT$impl$u20$$u5b$T$u5d$$GT$9ends_with17hb9455df252512eddE

	.section	".text._ZN69_$LT$T$u20$as$u20$core..array..equality..SpecArrayEq$LT$U$C$_$GT$$GT$7spec_ne17ha0a6402021d24fd7E","ax",@progbits
	.globl	_ZN69_$LT$T$u20$as$u20$core..array..equality..SpecArrayEq$LT$U$C$_$GT$$GT$7spec_ne17ha0a6402021d24fd7E
	.p2align	2
	.type	_ZN69_$LT$T$u20$as$u20$core..array..equality..SpecArrayEq$LT$U$C$_$GT$$GT$7spec_ne17ha0a6402021d24fd7E,@function
_ZN69_$LT$T$u20$as$u20$core..array..equality..SpecArrayEq$LT$U$C$_$GT$$GT$7spec_ne17ha0a6402021d24fd7E:
	ldrh	w8, [x0]
	ldrh	w9, [x1]
	cmp	w8, w9
	cset	w0, ne
	ret
.Lfunc_end2:
	.size	_ZN69_$LT$T$u20$as$u20$core..array..equality..SpecArrayEq$LT$U$C$_$GT$$GT$7spec_ne17ha0a6402021d24fd7E, .Lfunc_end2-_ZN69_$LT$T$u20$as$u20$core..array..equality..SpecArrayEq$LT$U$C$_$GT$$GT$7spec_ne17ha0a6402021d24fd7E

	.section	".text._ZN73_$LT$$u5b$A$u5d$$u20$as$u20$core..slice..cmp..SlicePartialEq$LT$B$GT$$GT$5equal17h9b7a288c06df2126E","ax",@progbits
	.globl	_ZN73_$LT$$u5b$A$u5d$$u20$as$u20$core..slice..cmp..SlicePartialEq$LT$B$GT$$GT$5equal17h9b7a288c06df2126E
	.p2align	2
	.type	_ZN73_$LT$$u5b$A$u5d$$u20$as$u20$core..slice..cmp..SlicePartialEq$LT$B$GT$$GT$5equal17h9b7a288c06df2126E,@function
_ZN73_$LT$$u5b$A$u5d$$u20$as$u20$core..slice..cmp..SlicePartialEq$LT$B$GT$$GT$5equal17h9b7a288c06df2126E:
	cmp	x1, x3
	b.ne	.LBB3_2
	str	x30, [sp, #-16]!
	mov	x8, x1
	mov	x1, x2
	mov	x2, x8
	bl	bcmp
	cmp	w0, #0
	cset	w0, eq
	ldr	x30, [sp], #16
	ret
.LBB3_2:
	mov	w0, wzr
	ret
.Lfunc_end3:
	.size	_ZN73_$LT$$u5b$A$u5d$$u20$as$u20$core..slice..cmp..SlicePartialEq$LT$B$GT$$GT$5equal17h9b7a288c06df2126E, .Lfunc_end3-_ZN73_$LT$$u5b$A$u5d$$u20$as$u20$core..slice..cmp..SlicePartialEq$LT$B$GT$$GT$5equal17h9b7a288c06df2126E

	.section	.text.nx_meminfo_bytes,"ax",@progbits
	.globl	nx_meminfo_bytes
	.p2align	2
	.type	nx_meminfo_bytes,@function
nx_meminfo_bytes:
	.cfi_startproc
	sub	sp, sp, #448
	stp	x29, x30, [sp, #352]
	stp	x28, x27, [sp, #368]
	stp	x26, x25, [sp, #384]
	stp	x24, x23, [sp, #400]
	stp	x22, x21, [sp, #416]
	stp	x20, x19, [sp, #432]
	.cfi_def_cfa_offset 448
	.cfi_offset w19, -8
	.cfi_offset w20, -16
	.cfi_offset w21, -24
	.cfi_offset w22, -32
	.cfi_offset w23, -40
	.cfi_offset w24, -48
	.cfi_offset w25, -56
	.cfi_offset w26, -64
	.cfi_offset w27, -72
	.cfi_offset w28, -80
	.cfi_offset w30, -88
	.cfi_offset w29, -96
	mov	w19, w0
	add	x0, sp, #96
	mov	w1, wzr
	mov	w2, #256
	str	xzr, [sp, #16]
	str	xzr, [sp, #32]
	str	xzr, [sp, #48]
	str	xzr, [sp, #64]
	str	xzr, [sp, #80]
	bl	memset
	adrp	x0, .Lanon.b627c633927811f13ee130f1c3a89c9e.1
	add	x0, x0, :lo12:.Lanon.b627c633927811f13ee130f1c3a89c9e.1
	adrp	x1, .Lanon.b627c633927811f13ee130f1c3a89c9e.0
	add	x1, x1, :lo12:.Lanon.b627c633927811f13ee130f1c3a89c9e.0
	bl	fopen
	cbz	x0, .LBB4_104
	mov	x20, x0
	add	x0, sp, #96
	mov	w1, #256
	mov	x2, x20
	bl	fgets
	cbz	x0, .LBB4_105
	add	x8, sp, #16
	mov	x28, #13824
	mov	x21, xzr
	mov	x22, xzr
	mov	w29, wzr
	add	x9, x8, #16
	add	x24, x8, #32
	add	x25, x8, #48
	add	x26, x8, #64
	mov	w27, #1
	movk	x28, #1, lsl #32
	str	x9, [sp, #8]
.LBB4_3:
	add	x0, sp, #96
	bl	strlen
	cmp	x0, #255
	b.ne	.LBB4_5
	ldrb	w8, [sp, #350]
	cmp	w8, #10
	cset	w23, ne
	orr	w8, w29, w23
	tbz	w8, #0, .LBB4_6
	b	.LBB4_46
.LBB4_5:
	tbnz	w29, #0, .LBB4_45
.LBB4_6:
	mov	w11, wzr
	mov	w13, wzr
	add	x10, sp, #96
	mov	x12, x0
	add	x14, sp, #96
.LBB4_7:
	tbnz	w13, #0, .LBB4_44
	mov	x8, x14
	mov	x9, xzr
	cbz	x12, .LBB4_13
.LBB4_9:
	ldrb	w13, [x8, x9]
	lsl	x14, x27, x13
	cmp	w13, #32
	and	x13, x14, x28
	ccmp	x13, #0, #4, ls
	b.ne	.LBB4_12
	add	x9, x9, #1
	cmp	x12, x9
	b.ne	.LBB4_9
	mov	w11, #1
	mov	x14, x8
	mov	w13, #1
	mov	x9, x12
	cbz	x9, .LBB4_7
	b	.LBB4_14
.LBB4_12:
	mvn	x10, x9
	add	x14, x8, x9
	mov	w13, wzr
	add	x0, x10, x12
	add	x10, x14, #1
	mov	x12, x0
	mov	x14, x10
	cbz	x9, .LBB4_7
	b	.LBB4_14
.LBB4_13:
	mov	w11, #1
	mov	x14, x8
	mov	w13, #1
	cbz	x9, .LBB4_7
.LBB4_14:
	mov	x14, x0
	mov	x1, x10
	mov	w17, w11
.LBB4_15:
	tbnz	w17, #0, .LBB4_44
	mov	x12, x1
	mov	x13, xzr
	cbz	x14, .LBB4_21
.LBB4_17:
	ldrb	w15, [x12, x13]
	lsl	x16, x27, x15
	cmp	w15, #32
	and	x15, x16, x28
	ccmp	x15, #0, #4, ls
	b.ne	.LBB4_20
	add	x13, x13, #1
	cmp	x14, x13
	b.ne	.LBB4_17
	mov	w11, #1
	mov	x1, x12
	mov	w17, #1
	mov	x13, x14
	b	.LBB4_22
.LBB4_20:
	mvn	x10, x13
	add	x15, x12, x13
	mov	w17, wzr
	add	x0, x10, x14
	add	x10, x15, #1
	mov	x14, x0
	mov	x1, x10
	b	.LBB4_22
.LBB4_21:
	mov	w11, #1
	mov	x1, x12
	mov	w17, #1
.LBB4_22:
	mov	x15, x0
	mov	x2, x10
	mov	w16, w11
	cbz	x13, .LBB4_15
.LBB4_23:
	mov	x14, x2
	mov	w1, w11
	mov	x17, x15
.LBB4_24:
	tbnz	w16, #0, .LBB4_44
	mov	x15, x17
	mov	w11, w1
	mov	x17, xzr
	mov	w1, #1
	mov	w16, #1
	cbz	x15, .LBB4_24
	mov	x17, xzr
.LBB4_27:
	ldrb	w16, [x14, x17]
	lsl	x1, x27, x16
	cmp	w16, #32
	and	x16, x1, x28
	ccmp	x16, #0, #4, ls
	b.ne	.LBB4_30
	add	x17, x17, #1
	cmp	x15, x17
	b.ne	.LBB4_27
	mov	w11, #1
	mov	x2, x14
	mov	w16, #1
	mov	x17, x15
	cbz	x17, .LBB4_23
	b	.LBB4_31
.LBB4_30:
	mvn	x10, x17
	add	x1, x14, x17
	mov	w16, wzr
	add	x0, x10, x15
	add	x10, x1, #1
	mov	x15, x0
	mov	x2, x10
	cbz	x17, .LBB4_23
.LBB4_31:
	cmp	x17, #2
	b.ne	.LBB4_44
	ldrh	w14, [x14]
	mov	w15, #17003
	cmp	w14, w15
	b.ne	.LBB4_44
.LBB4_33:
	tbnz	w11, #0, .LBB4_39
	mov	x14, x0
	mov	x0, xzr
	mov	w11, #1
	cbz	x14, .LBB4_33
	mov	x15, xzr
.LBB4_36:
	ldrb	w11, [x10, x15]
	lsl	x16, x27, x11
	cmp	w11, #32
	and	x11, x16, x28
	ccmp	x11, #0, #4, ls
	b.ne	.LBB4_38
	add	x15, x15, #1
	cmp	x14, x15
	b.ne	.LBB4_36
	b	.LBB4_44
.LBB4_38:
	mvn	x16, x15
	add	x10, x10, x15
	mov	w11, wzr
	add	x0, x16, x14
	add	x10, x10, #1
	cbz	x15, .LBB4_33
	b	.LBB4_44
.LBB4_39:
	mov	x10, xzr
.LBB4_40:
	cbz	x13, .LBB4_47
	ldrb	w11, [x12], #1
	sub	w11, w11, #48
	cmp	w11, #9
	b.hi	.LBB4_44
	mov	w14, #10
	umulh	x14, x10, x14
	cmp	xzr, x14
	b.ne	.LBB4_44
	add	x10, x10, x10, lsl #2
	sub	x13, x13, #1
	lsl	x10, x10, #1
	cmn	x10, w11, uxtb
	add	x10, x10, w11, uxtb
	b.lo	.LBB4_40
.LBB4_44:
	cmp	w19, #0
	csel	x8, x22, x21, eq
	cbnz	x8, .LBB4_108
.LBB4_45:
	mov	w23, wzr
.LBB4_46:
	add	x0, sp, #96
	mov	w1, #256
	mov	x2, x20
	bl	fgets
	mov	w29, w23
	cbnz	x0, .LBB4_3
	b	.LBB4_106
.LBB4_47:
	cmp	x9, #9
	b.gt	.LBB4_61
	cmp	x9, #8
	b.eq	.LBB4_76
	cmp	x9, #9
	b.ne	.LBB4_44
	ldrb	w9, [x8]
	cmp	w9, #83
	b.eq	.LBB4_94
	cmp	w9, #77
	b.ne	.LBB4_44
	ldrb	w9, [x8, #1]
	cmp	w9, #101
	b.ne	.LBB4_44
	ldrb	w9, [x8, #2]
	cmp	w9, #109
	b.ne	.LBB4_44
	ldrb	w9, [x8, #3]
	cmp	w9, #84
	b.ne	.LBB4_44
	ldrb	w9, [x8, #4]
	cmp	w9, #111
	b.ne	.LBB4_44
	ldrb	w9, [x8, #5]
	cmp	w9, #116
	b.ne	.LBB4_44
	ldrb	w9, [x8, #6]
	cmp	w9, #97
	b.ne	.LBB4_44
	ldrb	w9, [x8, #7]
	cmp	w9, #108
	b.ne	.LBB4_44
	ldrb	w8, [x8, #8]
	cmp	w8, #58
	b.ne	.LBB4_44
	add	x8, sp, #16
	b	.LBB4_102
.LBB4_61:
	cmp	x9, #10
	b.eq	.LBB4_84
	cmp	x9, #13
	b.ne	.LBB4_44
	ldrb	w9, [x8]
	cmp	w9, #77
	b.ne	.LBB4_44
	ldrb	w9, [x8, #1]
	cmp	w9, #101
	b.ne	.LBB4_44
	ldrb	w9, [x8, #2]
	cmp	w9, #109
	b.ne	.LBB4_44
	ldrb	w9, [x8, #3]
	cmp	w9, #65
	b.ne	.LBB4_44
	ldrb	w9, [x8, #4]
	cmp	w9, #118
	b.ne	.LBB4_44
	ldrb	w9, [x8, #5]
	cmp	w9, #97
	b.ne	.LBB4_44
	ldrb	w9, [x8, #6]
	cmp	w9, #105
	b.ne	.LBB4_44
	ldrb	w9, [x8, #7]
	cmp	w9, #108
	b.ne	.LBB4_44
	ldrb	w9, [x8, #8]
	cmp	w9, #97
	b.ne	.LBB4_44
	ldrb	w9, [x8, #9]
	cmp	w9, #98
	b.ne	.LBB4_44
	ldrb	w9, [x8, #10]
	cmp	w9, #108
	b.ne	.LBB4_44
	ldrb	w9, [x8, #11]
	cmp	w9, #101
	b.ne	.LBB4_44
	ldrb	w8, [x8, #12]
	cmp	w8, #58
	ldr	x8, [sp, #8]
	b.ne	.LBB4_44
	b	.LBB4_102
.LBB4_76:
	ldrb	w9, [x8]
	cmp	w9, #77
	b.ne	.LBB4_44
	ldrb	w9, [x8, #1]
	cmp	w9, #101
	b.ne	.LBB4_44
	ldrb	w9, [x8, #2]
	cmp	w9, #109
	b.ne	.LBB4_44
	ldrb	w9, [x8, #3]
	cmp	w9, #70
	b.ne	.LBB4_44
	ldrb	w9, [x8, #4]
	cmp	w9, #114
	b.ne	.LBB4_44
	ldrb	w9, [x8, #5]
	cmp	w9, #101
	b.ne	.LBB4_44
	ldrb	w9, [x8, #6]
	cmp	w9, #101
	b.ne	.LBB4_44
	ldrb	w8, [x8, #7]
	cmp	w8, #58
	mov	x8, x24
	b.ne	.LBB4_44
	b	.LBB4_102
.LBB4_84:
	ldrb	w9, [x8]
	cmp	w9, #83
	b.ne	.LBB4_44
	ldrb	w9, [x8, #1]
	cmp	w9, #119
	b.ne	.LBB4_44
	ldrb	w9, [x8, #2]
	cmp	w9, #97
	b.ne	.LBB4_44
	ldrb	w9, [x8, #3]
	cmp	w9, #112
	b.ne	.LBB4_44
	ldrb	w9, [x8, #4]
	cmp	w9, #84
	b.ne	.LBB4_44
	ldrb	w9, [x8, #5]
	cmp	w9, #111
	b.ne	.LBB4_44
	ldrb	w9, [x8, #6]
	cmp	w9, #116
	b.ne	.LBB4_44
	ldrb	w9, [x8, #7]
	cmp	w9, #97
	b.ne	.LBB4_44
	ldrb	w9, [x8, #8]
	cmp	w9, #108
	b.ne	.LBB4_44
	ldrb	w8, [x8, #9]
	cmp	w8, #58
	mov	x8, x25
	b.ne	.LBB4_44
	b	.LBB4_102
.LBB4_94:
	ldrb	w9, [x8, #1]
	cmp	w9, #119
	b.ne	.LBB4_44
	ldrb	w9, [x8, #2]
	cmp	w9, #97
	b.ne	.LBB4_44
	ldrb	w9, [x8, #3]
	cmp	w9, #112
	b.ne	.LBB4_44
	ldrb	w9, [x8, #4]
	cmp	w9, #70
	b.ne	.LBB4_44
	ldrb	w9, [x8, #5]
	cmp	w9, #114
	b.ne	.LBB4_44
	ldrb	w9, [x8, #6]
	cmp	w9, #101
	b.ne	.LBB4_44
	ldrb	w9, [x8, #7]
	cmp	w9, #101
	b.ne	.LBB4_44
	ldrb	w8, [x8, #8]
	cmp	w8, #58
	mov	x8, x26
	b.ne	.LBB4_44
.LBB4_102:
	ldr	w9, [x8]
	tbnz	w9, #0, .LBB4_44
	stp	x27, x10, [x8]
	ldr	x22, [sp, #32]
	ldr	x21, [sp, #16]
	b	.LBB4_44
.LBB4_104:
	bl	__errno_location
	mov	x8, xzr
	b	.LBB4_110
.LBB4_105:
	mov	x22, xzr
	mov	x21, xzr
.LBB4_106:
	mov	x0, x20
	bl	ferror
	cbz	w0, .LBB4_108
	bl	__errno_location
	ldr	w24, [x0]
	mov	w23, wzr
	mov	w21, #2
	b	.LBB4_109
.LBB4_108:
	ldp	w23, w24, [sp, #24]
	ldr	x25, [sp, #40]
.LBB4_109:
	mov	x0, x20
	bl	fclose
	mov	w8, w23
	cmp	x21, #2
	orr	x8, x8, x24, lsl #32
	b.ne	.LBB4_111
.LBB4_110:
	tst	w8, #0x1
	mov	x8, #-2
	cinc	x0, x8, eq
	b	.LBB4_112
.LBB4_111:
	cmp	w19, #0
	csel	x8, x25, x8, eq
	csel	w10, w22, w21, eq
	lsr	x9, x8, #54
	lsl	x8, x8, #10
	cmp	x9, #0
	cset	w9, eq
	tst	w10, w9
	mov	x9, #-2
	csel	x0, x8, x9, ne
.LBB4_112:
	ldp	x20, x19, [sp, #432]
	ldp	x22, x21, [sp, #416]
	ldp	x24, x23, [sp, #400]
	ldp	x26, x25, [sp, #384]
	ldp	x28, x27, [sp, #368]
	ldp	x29, x30, [sp, #352]
	add	sp, sp, #448
	ret
.Lfunc_end4:
	.size	nx_meminfo_bytes, .Lfunc_end4-nx_meminfo_bytes
	.cfi_endproc

	.type	.Lanon.b627c633927811f13ee130f1c3a89c9e.0,@object
	.section	.rodata.str1.1,"aMS",@progbits,1
.Lanon.b627c633927811f13ee130f1c3a89c9e.0:
	.asciz	"re"
	.size	.Lanon.b627c633927811f13ee130f1c3a89c9e.0, 3

	.type	.Lanon.b627c633927811f13ee130f1c3a89c9e.1,@object
.Lanon.b627c633927811f13ee130f1c3a89c9e.1:
	.asciz	"/proc/meminfo"
	.size	.Lanon.b627c633927811f13ee130f1c3a89c9e.1, 14

	.ident	"rustc version 1.88.0 (6b00bc388 2025-06-23)"
	.section	".note.GNU-stack","",@progbits
