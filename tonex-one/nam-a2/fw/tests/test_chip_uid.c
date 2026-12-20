/* chip_uid.h: the unique ID's hex text, as it goes into the USB serial and the PING reply. */
#define CHIP_UID_HOST_TEST
#include "../chip_uid.h"
#include <stdio.h>
#include <string.h>

int main(void) {
    char s[CHIP_UID_HEX_LEN + 1u];
    int fails = 0;
    chip_uid_hex_from(0x0123ABCDu, 0x89EF4567u, s);
    if (strcmp(s, "0123ABCD89EF4567") != 0) { printf("FAIL hex: %s\n", s); fails++; }
    chip_uid_hex_from(0u, 0xFFFFFFFFu, s);
    if (strcmp(s, "00000000FFFFFFFF") != 0) { printf("FAIL edges: %s\n", s); fails++; }
    if (strlen(s) != CHIP_UID_HEX_LEN) { printf("FAIL length\n"); fails++; }
    if (!fails) printf("test_chip_uid: OK\n");
    return fails ? 1 : 0;
}
