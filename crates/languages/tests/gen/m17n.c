/* What m17n-lib makes of keys, a word a line: m17n LANGUAGE NAME < keys. */
#include <m17n.h>
#include <stdio.h>
#include <string.h>

static void feed(MInputContext *ic, MText *out, char key) {
    char name[2] = {key, 0};
    MSymbol symbol = msymbol(name);
    if (minput_filter(ic, symbol, NULL))
        return;
    MText *made = mtext();
    int unused = minput_lookup(ic, symbol, NULL, made);
    mtext_cat(out, made);
    if (unused)
        mtext_cat_char(out, key);
    m17n_object_unref(made);
}

int main(int argc, char **argv) {
    char line[4096];
    if (argc != 3)
        return 2;
    M17N_INIT();
    MInputMethod *im = minput_open_im(msymbol(argv[1]), msymbol(argv[2]), NULL);
    if (merror_code != 0 || !im)
        return 1;
    MConverter *utf8 = mconv_stream_converter(msymbol("utf-8"), stdout);
    while (fgets(line, sizeof line, stdin)) {
        line[strcspn(line, "\n")] = 0;
        MInputContext *ic = minput_create_ic(im, NULL);
        MText *out = mtext();
        for (char *key = line; *key; key++)
            feed(ic, out, *key);
        feed(ic, out, ' ');
        mconv_encode(utf8, out);
        fflush(stdout);
        puts("");
        fflush(stdout);
        m17n_object_unref(out);
        minput_destroy_ic(ic);
    }
    return 0;
}
