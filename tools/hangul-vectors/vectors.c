// Runs key sequences through libhangul's 2-bul automaton and prints what it does after each key.
// Input: one sequence per line, printable ASCII, '~' for backspace. Output: one JSON object per line.
#include <stdio.h>
#include <string.h>
#include <hangul.h>

static void put_utf8(const ucschar *s) {
    for (; s && *s; s++) {
        ucschar c = *s;
        if (c == '"' || c == '\\') printf("\\%c", (char)c);
        else if (c < 0x80) putchar((int)c);
        else if (c < 0x800) printf("%c%c", 0xC0 | (c >> 6), 0x80 | (c & 0x3F));
        else printf("%c%c%c", 0xE0 | (c >> 12), 0x80 | ((c >> 6) & 0x3F), 0x80 | (c & 0x3F));
    }
}

int main(void) {
    char line[4096];
    HangulInputContext *ic = hangul_ic_new("2");
    while (fgets(line, sizeof line, stdin)) {
        line[strcspn(line, "\n")] = 0;
        hangul_ic_reset(ic);
        printf("{\"keys\":\"");
        for (char *k = line; *k; k++) {
            if (*k == '"' || *k == '\\') putchar('\\');
            putchar(*k);
        }
        printf("\",\"steps\":[");
        for (char *k = line; *k; k++) {
            int consumed = *k == '~' ? hangul_ic_backspace(ic) : hangul_ic_process(ic, *k);
            printf("%s[%s,\"", k == line ? "" : ",", consumed ? "true" : "false");
            put_utf8(hangul_ic_get_commit_string(ic));
            printf("\",\"");
            put_utf8(hangul_ic_get_preedit_string(ic));
            printf("\"]");
        }
        printf("],\"flush\":\"");
        put_utf8(hangul_ic_flush(ic));
        printf("\"}\n");
    }
    hangul_ic_delete(ic);
    return 0;
}
