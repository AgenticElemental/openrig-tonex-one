/* Tuner text for the TONEX Pedal's 14-segment display (ik125 front panel).
 * No hardware access: host-tested by fw/tests/test_ik125_tuner_text.c. */
#ifndef TONEX_IK125_TUNER_TEXT_H
#define TONEX_IK125_TUNER_TEXT_H

#define IK125_TUNER_TEXT_LEN 9u  /* 7 cells + the dot of a sharp + NUL */

/* The note sits in the middle of 7 cells and one arrow moves away from it as the pitch drifts:
 *   "--)A(--"  in tune (within 4 cents)      "--)A.(--" the dot is the sharp sign (A#)
 *   "--)A---"  flat, up to 15 cents          "---A(--"  sharp, up to 15 cents
 *   "-)-A---"  flat, up to 30 cents          "---A-(-"  sharp, up to 30 cents
 *   ")--A---"  flat, more than 30 cents      "---A--("  sharp, more than 30 cents
 *   "-------"  no pitch
 * Seen on a real panel: + - * / _ ( ) % are drawn, '.' shares the cell of the character before it,
 * and > < = # \ ' " & ^ stay blank. Spaces at the ends are dropped when the panel centres the text,
 * so every cell holds a '-' to keep the note in place. */
static inline void ik125_tuner_text(char out[IK125_TUNER_TEXT_LEN], int locked, int midi_note, int cents) {
    static const char k_name[13]  = "CCDDEFFGGAAB";
    static const char k_sharp[13] = ".#.#..#.#.#.";
    char cell[7];
    int pc = midi_note % 12;
    int sharp = 0;
    for (int i = 0; i < 7; i++) cell[i] = '-';
    if (locked && pc >= 0) {
        int off  = (cents < 0) ? -cents : cents;
        int away = (off <= 15) ? 1 : ((off <= 30) ? 2 : 3);
        cell[3] = k_name[pc];
        sharp   = (k_sharp[pc] == '#');
        if (off <= 4)       { cell[2] = ')'; cell[4] = '('; }
        else if (cents < 0) { cell[3 - away] = ')'; }
        else                { cell[3 + away] = '('; }
    }
    int n = 0;
    for (int i = 0; i < 7; i++) {
        out[n++] = cell[i];
        if (i == 3 && sharp) out[n++] = '.';
    }
    out[n] = '\0';
}

#endif /* TONEX_IK125_TUNER_TEXT_H */
