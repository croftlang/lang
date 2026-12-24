; add_seven for z88dk's zsdcc: the number comes in DEHL, low word in HL,
; and goes back the same way.
        INCLUDE "croft_uses.inc"

        SECTION code_user

IFDEF CROFT_USES_add_seven
        PUBLIC _add_seven
_add_seven:
        ld bc, 7
        add hl, bc
        ret nc
        inc de
        ret
ENDIF

IFDEF CROFT_USES_silence
        PUBLIC _silence
        EXTERN _missing_routine
_silence:
        jp _missing_routine
ENDIF
