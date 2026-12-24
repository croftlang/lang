; add_seven for cc65: the number comes in A, X and sreg, low byte first,
; and goes back the same way.
        .include "croft_uses.inc"
        .importzp sreg

.ifdef CROFT_USES_add_seven
        .export _add_seven
_add_seven:
        clc
        adc #7
        bcc done
        inx
        bne done
        inc sreg
        bne done
        inc sreg+1
done:
        rts
.endif

.ifdef CROFT_USES_silence
        .export _silence
        .import _missing_routine
_silence:
        jmp _missing_routine
.endif
