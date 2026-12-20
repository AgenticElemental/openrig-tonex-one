/* Host unit tests for the TONEX Pedal tuner text (fw/ik125_tuner_text.h).
 * Built & run via: sh fw/tests/run_host_tests.sh */
#include <stdio.h>
#include <string.h>

#include "../ik125_tuner_text.h"

static int g_failed;

static void expect(int locked, int note, int cents, const char *want) {
    char got[IK125_TUNER_TEXT_LEN];
    memset(got, 'x', sizeof(got));
    ik125_tuner_text(got, locked, note, cents);
    if (strcmp(got, want) != 0) {
        printf("  FAIL locked=%d note=%d cents=%d: got \"%s\", want \"%s\"\n", locked, note, cents, got, want);
        g_failed = 1;
    }
}

static void test_arrow_positions(void) {
    printf("the arrow moves outward: left = flat, right = sharp, both = in tune\n");
    expect(0, 45, 0, "-------");
    expect(1, 45, 0, "--)A(--");
    expect(1, 45, -4, "--)A(--");
    expect(1, 45, 4, "--)A(--");
    expect(1, 45, -5, "--)A---");
    expect(1, 45, -15, "--)A---");
    expect(1, 45, -16, "-)-A---");
    expect(1, 45, -30, "-)-A---");
    expect(1, 45, -31, ")--A---");
    expect(1, 45, 5, "---A(--");
    expect(1, 45, 15, "---A(--");
    expect(1, 45, 16, "---A-(-");
    expect(1, 45, 30, "---A-(-");
    expect(1, 45, 31, "---A--(");
}

static void test_sharps_have_a_dot(void) {
    printf("a sharp is the note letter with a dot, in the same cell\n");
    expect(1, 46, 0, "--)A.(--");
    expect(1, 46, 20, "---A.-(-");
    expect(1, 46, -50, ")--A.---");
    static const char *const k_names[12] = {
        "C(", "C.(", "D(", "D.(", "E(", "F(", "F.(", "G(", "G.(", "A(", "A.(", "B("
    };
    for (int pc = 0; pc < 12; pc++) {
        char want[IK125_TUNER_TEXT_LEN];
        snprintf(want, sizeof(want), "--)%s--", k_names[pc]);
        expect(1, 36 + pc, 0, want);
    }
}

/* Any input: 7 cells, and only glyphs the panel draws. */
static void test_every_text_fits_and_is_drawn(void) {
    printf("every text is 7 cells of glyphs the panel can draw\n");
    for (int locked = 0; locked < 2; locked++) {
        for (int note = 0; note < 128; note++) {
            for (int cents = -128; cents < 128; cents++) {
                char s[IK125_TUNER_TEXT_LEN];
                ik125_tuner_text(s, locked, note, cents);
                int cells = 0;
                for (const char *p = s; *p; p++) if (*p != '.') cells++;
                if (cells != 7 || strspn(s, "-().ABCDEFG") != strlen(s)) {
                    printf("  FAIL locked=%d note=%d cents=%d: \"%s\"\n", locked, note, cents, s);
                    g_failed = 1;
                    return;
                }
            }
        }
    }
}

int main(void) {
    test_arrow_positions();
    test_sharps_have_a_dot();
    test_every_text_fits_and_is_drawn();
    if (g_failed) return 1;
    printf("test_ik125_tuner_text: OK\n");
    return 0;
}
