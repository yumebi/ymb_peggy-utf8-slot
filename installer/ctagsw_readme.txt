ctagsw - Universal Ctags を Peggy の TAGS コマンドとして使うためのラッパー

Universal Ctags 本体は同梱していません(GPL)。別途入手してください。
  https://github.com/universal-ctags/ctags-win32/releases

使い方
1. Universal Ctags の ctags.exe を、このフォルダーに ctags-real.exe という名前でコピーする。
   (または uctags\ctags.exe として置く。環境変数 CTAGSW_REAL にフルパスを指定してもよい)
2. Peggy でプロジェクトを開き、「検索」→「シンボル検索」→「定義位置ブラウザ」→「高度な設定」の
   「TAGSコマンド」に、このフォルダーの ctagsw.exe のフルパスを入れる(欄は全選択してから入れる)。
3. 「更新」でタグを作る。

制限
- Peggy の言語定義にある言語だけが対象(Python・Go のファイルはタグにならない)。
- C は Universal Ctags でも非 ASCII の識別子が切れる。JS などは取れる。
- CTAGSW_LOG=<ファイル> で、Peggy から受け取ったコマンドラインを記録する。

詳しくは、リポジトリの README を参照してください。
