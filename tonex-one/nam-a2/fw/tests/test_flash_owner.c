/* Host unit tests for fw/flash_owner.h and busy-aware fw/autosave.c (Stage A1).
 *   sh fw/tests/run_host_tests.sh */
#include <stdio.h>
#include <string.h>

#include "../flash_owner.h"
#include "../autosave.c"

static int g_fail;
#define CHECK(cond, what) do { if (!(cond)) { printf("FAIL %s:%d %s\n", __FILE__, __LINE__, what); g_fail = 1; } } while (0)

/* Minimal dsp.h stubs needed by autosave.c */
static int g_hold_req;
static int g_hold_silent;
static int g_hold_calls;
static int g_slot_saves;

void dsp_set_output_hold(int hold) { g_hold_req = hold ? 1 : 0; g_hold_calls++; }
int  dsp_output_silent(void) { return g_hold_req && g_hold_silent; }
void dsp_save_edits_to_slot(int slot) { (void)slot; g_slot_saves++; }

static void ownership_exclusion_and_finalize(void) {
    flash_owner_state_t s;
    memset(&s, 0, sizeof(s));
    CHECK(flash_owner_get(&s) == FLASH_IDLE && !flash_owner_is_busy(&s), "starts IDLE");
    CHECK(!flash_owner_try_acquire(&s, FLASH_IDLE), "cannot acquire IDLE");
    CHECK(!flash_owner_try_acquire(&s, FLASH_INSTALL_FINALIZE), "cannot acquire FINALIZE directly");
    CHECK(!flash_owner_begin_finalize(&s), "cannot begin finalize from IDLE");

    const flash_owner_t owners[4] = { FLASH_COMPARE, FLASH_BACKUP, FLASH_INSTALL, FLASH_PERSIST };
    for (int i = 0; i < 4; i++) {
        CHECK(flash_owner_try_acquire(&s, owners[i]), "acquire owner from IDLE");
        CHECK(flash_owner_is_busy(&s) && flash_owner_get(&s) == owners[i], "owner active");
        for (int j = 0; j < 4; j++) {
            CHECK(!flash_owner_try_acquire(&s, owners[j]), "blocks every concurrent owner");
        }
        CHECK(!flash_owner_release(&s, owners[(i + 1) % 4]), "wrong owner cannot release");
        CHECK(!flash_owner_schedule_reboot(&s, 1u), "cannot schedule reboot while owner active");
        if (owners[i] != FLASH_INSTALL) {
            CHECK(!flash_owner_begin_finalize(&s), "finalize only allowed from FLASH_INSTALL");
        }
        CHECK(flash_owner_release(&s, owners[i]), "matching owner releases");
        CHECK(!flash_owner_is_busy(&s) && flash_owner_get(&s) == FLASH_IDLE, "back to IDLE");
    }

    /* FLASH_INSTALL -> FLASH_INSTALL_FINALIZE -> FLASH_IDLE */
    CHECK(flash_owner_try_acquire(&s, FLASH_INSTALL), "acquire INSTALL");
    CHECK(!flash_owner_allows_persist(&s), "INSTALL alone does not allow persist");
    CHECK(flash_owner_begin_finalize(&s), "INSTALL -> INSTALL_FINALIZE");
    CHECK(flash_owner_get(&s) == FLASH_INSTALL_FINALIZE && flash_owner_allows_persist(&s), "FINALIZE allows persist");
    CHECK(!flash_owner_try_acquire(&s, FLASH_BACKUP), "FINALIZE blocks BACKUP");
    CHECK(!flash_owner_release(&s, FLASH_INSTALL), "cannot release INSTALL while in FINALIZE");
    CHECK(flash_owner_end_finalize(&s), "FINALIZE -> IDLE");
    CHECK(!flash_owner_is_busy(&s), "IDLE after finalize");
}

static void reboot_pending_blocks_all_flash_ops(void) {
    flash_owner_state_t s = { FLASH_IDLE, 0u };
    CHECK(flash_owner_schedule_reboot(&s, 1u), "schedule reboot from IDLE");
    CHECK(flash_owner_is_busy(&s), "pending_reboot marks flash busy");
    CHECK(!flash_owner_try_acquire(&s, FLASH_BACKUP), "reboot pending blocks BACKUP");
    CHECK(!flash_owner_try_acquire(&s, FLASH_COMPARE), "reboot pending blocks COMPARE");
    CHECK(!flash_owner_try_acquire(&s, FLASH_INSTALL), "reboot pending blocks INSTALL");
    CHECK(!flash_owner_try_acquire(&s, FLASH_PERSIST), "reboot pending blocks PERSIST");
}

static void tempo_retains_due_when_busy_and_retries(void) {
    flash_owner_state_t s = { FLASH_IDLE, 0u };
    uint8_t bpm_due = 1u;
    int header_writes = 0;

    CHECK(flash_owner_try_acquire(&s, FLASH_BACKUP), "backup starts");
    if (!flash_owner_is_busy(&s)) { bpm_due = 0u; header_writes++; }
    CHECK(bpm_due == 1u && header_writes == 0, "tempo keeps bpm_due while flash busy");

    CHECK(flash_owner_release(&s, FLASH_BACKUP), "backup ends");
    if (!flash_owner_is_busy(&s)) { bpm_due = 0u; header_writes++; }
    CHECK(bpm_due == 0u && header_writes == 1, "tempo saves once flash is idle");
}

static void autosave_defers_cleanly_while_flash_busy(void) {
    g_hold_req = g_hold_silent = g_hold_calls = g_slot_saves = 0;
    g_enabled = g_writable = 0u;
    as_zero(g_saved_bits);
    as_zero(g_ram_bits);
    as_zero(g_committing);
    as_zero(g_saved_before);
    g_live_dirty = g_live_slot = g_ping_seen = g_failed = g_state = 0u;
    g_now = g_edit_tick = g_quiet_ticks = g_ping_tick = g_fail_tick = g_fade_ticks = 0u;

    autosave_init(1, 1, 0u);
    autosave_note_edit(3u);

    /* Settle + quiet time passes while backup owns flash: never enters ST_FADING. */
    for (int i = 0; i < 350; i++) {
        int ready = autosave_tick(0.0f, 0.0f, 1);
        CHECK(ready == 0 && g_state == ST_IDLE && g_hold_req == 0, "busy blocks ST_FADING without dropping edit");
    }
    CHECK(g_live_dirty == 1u && g_live_slot == 3u, "pending edit retained while busy");

    /* Once flash becomes idle, next tick begins fade, then aborts cleanly if flash turns busy mid-fade. */
    CHECK(autosave_tick(0.0f, 0.0f, 0) == 0 && g_state == ST_FADING && g_hold_req == 1, "enters ST_FADING when idle");
    CHECK(autosave_tick(0.0f, 0.0f, 1) == 0 && g_state == ST_IDLE && g_hold_req == 0,
          "mid-fade busy releases hold and resets to ST_IDLE");
    CHECK(g_failed == 0u && g_live_dirty == 1u, "busy abort does not trip 10s fail cooldown or drop edit");

    /* Idle again: fades to silence and commits without cooldown. */
    g_hold_silent = 1;
    CHECK(autosave_tick(0.0f, 0.0f, 0) == 0 && g_state == ST_FADING, "re-enters ST_FADING immediately when idle");
    CHECK(autosave_tick(0.0f, 0.0f, 0) == 1, "signals ready to write once silent");
    uint16_t mask = autosave_commit_begin();
    CHECK(mask == (1u << 3) && g_slot_saves == 1, "commits slot 3 edits");
    autosave_commit_end(1);
    CHECK(!as_any(g_ram_bits) && g_hold_req == 0, "clears ram mask and unholds after commit");
}

int main(void) {
    ownership_exclusion_and_finalize();
    reboot_pending_blocks_all_flash_ops();
    tempo_retains_due_when_busy_and_retries();
    autosave_defers_cleanly_while_flash_busy();
    if (g_fail) {
        printf("test_flash_owner: FAILED\n");
        return 1;
    }
    printf("test_flash_owner: all passed\n");
    return 0;
}
