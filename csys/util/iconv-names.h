/* The built-in charset names of libniji's iconv(3) (crates/core/src/iconv/mod.rs, `builtin_names`), listed by
 * `iconv -l` beside the installed charmaps. The core test `iconv_listing_names_match_the_builtins`
 * (crates/core/tests/iconv_cmd_names.rs) fails when this list and the library's table differ. */
static const char *const BUILTIN_NAMES[] = {
    "BIG5", "BIG-5", "BIG-FIVE", "BIGFIVE", "CN-BIG5", "CP950",
    "EUC-KR", "EUCKR", "CSEUCKR", "OSF0004000A", "CP949", "UHC", "MSCP949", "OSF100203B5", "GB18030",
    "CP932", "MS932", "WINDOWS-31J", "CSWINDOWS31J", "SJIS-OPEN", "SJIS-WIN",
    "CP936", "GBK", "MS936", "WINDOWS-936", "GB13000",
    "EUC-JP", "EUCJP", "UJIS", "CSEUCPKDFMTJAPANESE", "OSF00030010",
    "SHIFT_JIS", "SHIFT-JIS", "SJIS", "CSSHIFTJIS", "MS_KANJI",
    "ISO-2022-JP", "CSISO2022JP", "ISO2022JP", "UTF-7", "UTF7", "UTF-7-IMAP",
    "UTF-8", "UTF8", "ISO-10646/UTF8", "ISO-10646/UTF-8", "ISO-IR-193", "OSF05010001",
    "UTF-16", "UTF16", "UTF-16LE", "UTF16LE", "UTF-16BE", "UTF16BE",
    "UTF-32", "UTF32", "UTF-32LE", "UTF32LE", "UTF-32BE", "UTF32BE",
    "UCS-2", "UCS2", "ISO-10646/UCS2", "CSUNICODE", "UNICODE", "OSF00010100", "OSF00010101", "OSF00010102",
    "UCS-2LE", "UNICODELITTLE", "UCS-2BE", "UNICODEBIG",
    "UCS-4", "UCS4", "ISO-10646", "ISO-10646/UCS4", "10646-1:1993", "10646-1:1993/UCS4", "CSUCS4",
    "OSF00010104", "OSF00010105", "OSF00010106", "UCS-4BE", "UCS-4LE", "WCHAR_T",
    "ANSI_X3.4-1968", "ANSI_X3.4-1986", "ISO-IR-6", "ISO_646.IRV:1991", "ASCII", "ISO646-US", "US-ASCII",
    "US", "IBM367", "CP367", "CSASCII", "ANSI_X3.4", "IBM891", "CP891", "CSIBM891", "IBM903", "CP903", "CSIBM903",
    "OSF00010020", "OSF1002037B", "OSF10020387",
    "ISO-8859-1", "ISO_8859-1", "ISO8859-1", "LATIN1", "L1", "CP819",
    "ISO-IR-100", "ISO_8859-1:1987", "IBM819", "CSISOLATIN1", "8859_1", "OSF00010001",
    "ISO88591",
};
