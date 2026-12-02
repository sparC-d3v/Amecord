# Amecord

Discordの新クライアント(Phoenix)に出る「This app isn't available for your account」を消すやつ。

中身は大したことなくて、実験フラグの判定を常に「許可」で返すようにDiscord.exeを9バイト書き換えてるだけです。オフセット固定じゃなくて毎回バイナリから探すので、アップデートで配置が変わってもたぶん動きます。

## 使い方

```
amecord patch      # ゲート+開発者チェックのパッチ、Discord再起動、右下にウィジェット
amecord unpatch    # 全部元に戻す
amecord premium on # クライアント側Nitro機能(カスタムテーマ等)を解放
amecord premium off
amecord start      # Discordを起動、上部に"Amecord Loaded ^^"
amecord status     # 状態確認
```

`patch` / `premium` はDiscord起動中だと一度終了させてから続けます(それが嫌なら `--no-kill`、ただしその場合起動中は中断されます)。画面上部に「Amecord Loaded ^^」のバナー、右下に設定フォルダ/テーマフォルダを開ける小ウィジェットが出ます。どちらもフォーカスを奪いません。

`premium on` はクライアント内蔵のローカルオーバーライド(`libdiscord.premium_type_override = tier_2`)を有効にするだけです。カスタムテーマなどクライアント側のNitro機能が使えるようになります。サーバー側の特典は別です。

unpatchはサイドカーなしでも動きます。パッチが上書きするのは各関数の先頭数バイトだけで、その元のバイトはシグネチャが一致する全てのビルドで同じなので、どのバージョンでpatchしても `unpatch` 一発で戻せます。

## 設定パネル

```
amecord settings
```

Discordの右側にAmecordの設定パネルを出す。各機能のON/OFF(ピル表示)をクリックで切替。premium/メッセージロガーはその場で反映、パッチ系(gate/dev/killswitch)はDiscord起動中に切り替えると確認の2回クリック→適用(再起動を伴う)。フライアウトにも「Amecord設定」の項目あり。

## インジェクト(hook DLL)

```
cargo build --release        # amecord.exe と amecord_hook.dll ができる(同じ場所に置く)
amecord inject               # 起動中のDiscordにそのまま読み込む(再起動不要)
```

Discordが起動してなければ、suspendedで起動してから読み込む。`--pid N` で任意のプロセスを指定もできる。読み込まれたDLLは `%LOCALAPPDATA%\DiscordPhoenix\amecord_hook.log` にpidとexeパスを書く(動作確認用)。ここからプロセス内処理(GPUIフック、チャット内の削除メッセージ表示等)を伸ばしていく。

## テーマ

外観設定のカスタムテーマエディタを `premium on` で解放できます。`%LOCALAPPDATA%\DiscordPhoenix\themes\` はテーマファイル置き場として用意済み(自動適用は開発中)。

## ビルド

```
cargo build --release
```

依存クレートなし。Windows x64用です。(`hook/` のDLLも同様)

## 仕組み(要約)

Phoenixはまだαで、アカウントごとに「このクライアント使っていい人」の制限がかかってます。判定は `2026-11-phoenix-app-access` と `2026-11-phoenix-rollout` というapex実験のvariantが1かどうかで、クライアント内の2つの関数がそれを見ています。Amecordはその2つを常に1を返すようにするだけ。

- `variant-check` → `mov eax,1; ret`
- `allowed-wrapper` → `mov al,1; ret`

探し方は実験名の文字列からルールテーブルを引いて、コードからの参照を辿って関数を特定する流れ。詳しくは [NOTES.md](NOTES.md) に全部書きました。

## 注意

- 非公式です。規約的にどうかは自己判断で
- Phoenixはalphaなので、Discordの更新で壊れたらまた `patch` してください
- 自分のPC・自分のアカウント用に作ってます

## 謝辞

Phoenixのゲートまわりの調査は [sunbird](https://github.com/sunbird-tools/sunbird) の存在が大きな参考になりました(コードは参考にしていません)。
