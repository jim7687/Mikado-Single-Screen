/* [MIKADO] T140: "Exit Game" in Shin Megami Tensei IV's title menu, a fifth
 * item under Add-On Content that closes the game. See docs/EXIT.md.
 *
 * The title menu (its object at *0x0044E300) draws its items in f_002CA7FC,
 * i = 0..3: the name from title/TitleTable.tbb's first table (86 bytes an
 * entry: a 22-byte name, a 64-byte help line), at x = obj[0x40 + i*8] and
 * y = obj[0x44 + i*8] (floats), the cursor's item over a highlight bar. The
 * cursor is obj[8]; f_001E9990 moves it up and down, wrapping with & 3, and
 * on A runs the item's action by comparing it with 0..3.
 *
 * tools/build/src/patch.rs points those places at the hooks here: the loop
 * goes to 5, the fifth item sits one item's spacing under the fourth (its
 * place in the object would be obj[0x60], which holds other things), the
 * cursor wraps by 5, and A on the fifth calls mikado_exit_game, which asks
 * the port to close the window as its close button does. The fifth entry of
 * the table, its name and help line, is added by the port's runtime when it
 * loads the game's files (zakuro-core mods.rs), in English or in the
 * translation's language.
 */

#include <stdint.h>
#include <string.h>
#include "overrides.h"

/* the port's own, in src/main.rs: closes the game */
extern void mikado_exit_game(void);
/* [MIKADO] T152: whether Exit Game is in the menus (the setting exit_game) */
extern uint32_t mikado_exit_enabled(void);

/* the title menu's items: the game's four, and Exit Game when it's on */
static uint32_t title_items(void) {
    return mikado_exit_enabled() ? 5u : 4u;
}

static float as_float(uint32_t bits) {
    float f;
    memcpy(&f, &bits, 4);
    return f;
}

static uint32_t as_bits(float f) {
    uint32_t bits;
    memcpy(&bits, &f, 4);
    return bits;
}

/* how many items the title menu draws */
uint32_t smt4_title_items(Context *ctx) {
    (void)ctx;
    return title_items();
}

/* an item's y, read at p = obj + 0x44 + i*8: the fifth's, which the object
 * hasn't, is the fourth's plus the spacing of the third and the fourth */
uint32_t smt4_title_item_y(Context *ctx, uint32_t item, uint32_t p) {
    if (item < 4u)
        return mem_read32(ctx, p);
    uint32_t y4 = p - (item - 3u) * 8u;
    float fourth = as_float(mem_read32(ctx, y4));
    float third = as_float(mem_read32(ctx, y4 - 8u));
    return as_bits(fourth + (fourth - third) * (float)(item - 3u));
}

/* an item's x, read at p = obj + 0x40 + i*8: the fifth's is the fourth's */
uint32_t smt4_title_item_x(Context *ctx, uint32_t item, uint32_t p) {
    if (item < 4u)
        return mem_read32(ctx, p);
    return mem_read32(ctx, p - (item - 3u) * 8u);
}

/* the cursor moved up or down, wrapped round the items */
uint32_t smt4_title_wrap(Context *ctx, uint32_t cursor) {
    (void)ctx;
    int32_t c = (int32_t)cursor;
    int32_t n = (int32_t)title_items();
    return (uint32_t)(((c % n) + n) % n);
}

/* A on an item the game has no action for: the fifth closes the game */
void smt4_title_choose(Context *ctx, uint32_t cursor) {
    (void)ctx;
    if (cursor == 4u && mikado_exit_enabled())
        mikado_exit_game();
}

/* [MIKADO] T141: the Burroughs menu (the camp's page 9) shows a button for
 * each command of camp/CampComTable.tbb on that page; the port adds one,
 * action EXIT_ACTION (0x35 is a camp state already), after Play Log. Its
 * button is the base sprite plus an icon and a label of tex/commandmenu.ttd,
 * which f_002CCC28(action, &icon, &label, highlighted) picks by action, up to
 * 0x34: for EXIT_ACTION, the four records the port adds to the .ttd after the
 * game's 770 (tools/padicons/make_exit.py draws them into the atlas). */
#define EXIT_ACTION 0x36u
#define EXIT_ICON 0x302u
#define EXIT_LABEL 0x303u
#define EXIT_ICON_LIT 0x304u
#define EXIT_LABEL_LIT 0x305u

/* at f_002CCC28's return for actions it has no sprites for */
void smt4_camp_sprites(Context *ctx, uint32_t action, uint32_t icon, uint32_t label, uint32_t lit) {
    if (action != EXIT_ACTION)
        return;
    mem_write32(ctx, icon, lit ? EXIT_ICON_LIT : EXIT_ICON);
    mem_write32(ctx, label, lit ? EXIT_LABEL_LIT : EXIT_LABEL);
}

/* the camp menu's command chosen with A (f_00331ECC) */
void smt4_camp_choose(Context *ctx, uint32_t action) {
    (void)ctx;
    if (action == EXIT_ACTION)
        mikado_exit_game();
}
