/* The firmware version the pedal reports: PING reply 0x41 (bytes 5, 6 and 21) and HELLO_REPLY 0x65
 * (controller_proto.h). Bump FW_VERSION_PATCH with every new build that ships (AGENTS.md: a built
 * version number is never reused). */
#ifndef FW_VERSION_H
#define FW_VERSION_H

#define FW_VERSION_MAJOR 1u
#define FW_VERSION_MINOR 3u
#define FW_VERSION_PATCH 74u

/* The board's own test build (PING byte 24), counted per board on exp/tonex-pedal. The app gates
 * features on the version above, so a board build reports the version it is built from and this
 * number on top: the full-size TONEX Pedal's 1 is "v1.3.74-pedal.1". 0 = a regular release build.
 * Bump it with every full-size pedal build that goes to testers; never reuse one. */
#ifdef TONEX_PEDAL_IK129
#define FW_BOARD_BUILD 8u
#else
/* The ToneX One build of exp/tonex-pedal ships only as the app's RAM-only hardware check
 * ("v1.3.74-pedal.8", #25). Back to 0 when this branch becomes a ToneX One release. */
#define FW_BOARD_BUILD 8u
#endif

#endif
