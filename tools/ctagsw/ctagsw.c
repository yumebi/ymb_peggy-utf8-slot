/* ctagsw - lets Peggy Pro use Universal Ctags.
 *
 *   Peggy  --ctagsw-->  Universal Ctags
 *
 * Peggy runs "ctags" with options of the old Exuberant Ctags 5.6J (--jcode, --no-defines, --<lang>-types, ...) and
 * reads the result as CP932 (+ the utf8slot slots). This wrapper
 *   - drops the options Universal Ctags rejects,
 *   - converts the file list on stdin (CP932 + slots) to UTF-8,
 *   - converts what Universal Ctags writes (UTF-8) to CP932 + slots, so non-CP932 identifiers
 *     (emoji, rare kanji, ...) arrive as the slot characters Peggy edits with.
 *
 * Use: put ctagsw.exe and Universal Ctags' ctags.exe (as ctags-real.exe, or in uctags\ctags.exe, or set CTAGSW_REAL)
 * in one folder, and set Peggy's "TAGSコマンド" (定義位置ブラウザ > 高度な設定) to the full path of ctagsw.exe.
 * CTAGSW_LOG=<file> logs the received command line.
 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../../src/slot.h"

void Slot_Log(const char *fmt, ...) { (void)fmt; }

static int dropped(const char *a)
{
    static const char *pre[] = { "--jcode", "--no-defines", "--members", "--no-globals",
                                 "--ignore-indentation", "--language-force", NULL };
    for (int i = 0; pre[i]; i++)
        if (!strncmp(a, pre[i], strlen(pre[i]))) return 1;
    if (!strncmp(a, "--", 2) && strstr(a, "-types=")) return 1;   /* old --<lang>-types= syntax */
    return 0;
}

static char *read_all(HANDLE h, DWORD *n)
{
    DWORD cap = 1 << 16, len = 0, got;
    char *b = (char *)malloc(cap);
    while (ReadFile(h, b + len, cap - len, &got, NULL) && got) {
        len += got;
        if (len == cap) { cap *= 2; b = (char *)realloc(b, cap); }
    }
    *n = len;
    return b;
}

/* UTF-8 -> CP932 + slots (returns malloc'ed, *n = length) */
static char *utf8_to_slot(const char *s, DWORD n, DWORD *out)
{
    if (!n) { *out = 0; return (char *)malloc(1); }
    int wl = MultiByteToWideChar(CP_UTF8, 0, s, (int)n, NULL, 0);
    WCHAR *w = (WCHAR *)malloc(sizeof(WCHAR) * (wl + 1));
    MultiByteToWideChar(CP_UTF8, 0, s, (int)n, w, wl);
    int bl = Slot_WideCharToMultiByte(CP_ACP, 0, w, wl, NULL, 0, NULL, NULL);
    char *b = (char *)malloc(bl + 1);
    Slot_WideCharToMultiByte(CP_ACP, 0, w, wl, b, bl, NULL, NULL);
    free(w);
    *out = (DWORD)bl;
    return b;
}

/* CP932 + slots -> UTF-8 */
static char *slot_to_utf8(const char *s, DWORD n, DWORD *out)
{
    if (!n) { *out = 0; return (char *)malloc(1); }
    int wl = Slot_MultiByteToWideChar(CP_ACP, 0, s, (int)n, NULL, 0);
    WCHAR *w = (WCHAR *)malloc(sizeof(WCHAR) * (wl + 1));
    Slot_MultiByteToWideChar(CP_ACP, 0, s, (int)n, w, wl);
    int bl = WideCharToMultiByte(CP_UTF8, 0, w, wl, NULL, 0, NULL, NULL);
    char *b = (char *)malloc(bl + 1);
    WideCharToMultiByte(CP_UTF8, 0, w, wl, b, bl, NULL, NULL);
    free(w);
    *out = (DWORD)bl;
    return b;
}

static void write_all(HANDLE h, const char *b, DWORD n)
{
    DWORD w;
    while (n && WriteFile(h, b, n, &w, NULL) && w) { b += w; n -= w; }
}

static DWORD file_size(const char *p)
{
    HANDLE h = CreateFileA(p, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return 0;
    DWORD s = GetFileSize(h, NULL);
    CloseHandle(h);
    return s == INVALID_FILE_SIZE ? 0 : s;
}

/* convert the part of the file after 'from' (UTF-8 written by ctags) in place */
static void convert_file_tail(const char *p, DWORD from)
{
    HANDLE h = CreateFileA(p, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return;
    DWORD sz = GetFileSize(h, NULL), got;
    if (sz == INVALID_FILE_SIZE || sz < from) { CloseHandle(h); return; }
    char *all = (char *)malloc(sz + 1);
    ReadFile(h, all, sz, &got, NULL);
    CloseHandle(h);
    DWORD cl;
    char *conv = utf8_to_slot(all + from, sz - from, &cl);
    h = CreateFileA(p, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (h != INVALID_HANDLE_VALUE) {
        write_all(h, all, from);
        write_all(h, conv, cl);
        CloseHandle(h);
    }
    free(all); free(conv);
}

int main(int argc, char **argv)
{
    char self[MAX_PATH], real[MAX_PATH], *cmd = (char *)malloc(1 << 16);
    GetModuleFileNameA(NULL, self, MAX_PATH);
    char *sl = strrchr(self, '\\'); if (sl) *sl = 0;
    {
        char e[MAX_PATH];
        if (GetEnvironmentVariableA("CTAGSW_REAL", e, MAX_PATH)) lstrcpyA(real, e);
        else {
            wsprintfA(real, "%s\\ctags-real.exe", self);
            if (GetFileAttributesA(real) == INVALID_FILE_ATTRIBUTES) wsprintfA(real, "%s\\uctags\\ctags.exe", self);
        }
    }
    Slot_Init();
    Slot_LoadPersisted();

    char logp[MAX_PATH];
    FILE *lf = GetEnvironmentVariableA("CTAGSW_LOG", logp, MAX_PATH) ? fopen(logp, "ab") : NULL;
    const char *outfile = NULL;
    int from_stdin = 0;
    char *p = cmd; p += wsprintfA(p, "\"%s\"", real);
    if (lf) fprintf(lf, "ARGS:");
    for (int i = 1; i < argc; i++) {
        int d = dropped(argv[i]);
        if (lf) fprintf(lf, " [%s]%s", argv[i], d ? "(drop)" : "");
        if (d) continue;
        if (!strcmp(argv[i], "-o") && i + 1 < argc && strcmp(argv[i + 1], "-")) outfile = argv[i + 1];
        if (!strcmp(argv[i], "-L") && i + 1 < argc && !strcmp(argv[i + 1], "-")) from_stdin = 1;
        if (p - cmd > 60000) break;
        p += wsprintfA(p, " \"%s\"", argv[i]);
    }
    if (lf) { fprintf(lf, "\n"); fclose(lf); }

    DWORD base = outfile ? file_size(outfile) : 0;      /* -a: only convert what this run appends */

    SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE };
    HANDLE inR = NULL, inW = NULL, outR = NULL, outW = NULL;
    int capture_out = !outfile;
    if (from_stdin) { CreatePipe(&inR, &inW, &sa, 0); SetHandleInformation(inW, HANDLE_FLAG_INHERIT, 0); }
    if (capture_out) { CreatePipe(&outR, &outW, &sa, 0); SetHandleInformation(outR, HANDLE_FLAG_INHERIT, 0); }

    STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = from_stdin ? inR : GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = capture_out ? outW : GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) {
        fprintf(stderr, "ctagsw: cannot run %s\n", real);
        return 1;
    }
    if (inR) CloseHandle(inR);
    if (outW) CloseHandle(outW);
    if (from_stdin) {
        DWORD n, un;
        char *in = read_all(GetStdHandle(STD_INPUT_HANDLE), &n);
        char *u = slot_to_utf8(in, n, &un);
        write_all(inW, u, un);
        CloseHandle(inW);
        free(in); free(u);
    }
    if (capture_out) {
        DWORD n, cn;
        char *o = read_all(outR, &n);
        char *c = utf8_to_slot(o, n, &cn);
        write_all(GetStdHandle(STD_OUTPUT_HANDLE), c, cn);
        free(o); free(c);
    }
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD rc = 1; GetExitCodeProcess(pi.hProcess, &rc);
    if (outfile) convert_file_tail(outfile, base);
    return (int)rc;
}
