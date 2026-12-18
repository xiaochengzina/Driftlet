; Driftlet：MUI_LANGUAGEEX 要求本目录同时存在同名 .nsh（它 !include 的是
; .nsh，而 .nlf 由 LoadLanguageFile 直接加载）。这里只做一层转引，字符串仍取
; NSIS 出厂那份，因此升级 NSIS 时译文自动跟上——只有同目录的 {lang}.nlf
; 是副本（改动仅在表头第 7/8 行的字体与字号），升级时需重新对表。

!include "${NSISDIR}\Contrib\Language files\SimpChinese.nsh"
