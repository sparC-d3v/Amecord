# Amecord

Discordの新クライアント(Phoenix)に出る「This app isn't available for your account」を消すやつ。

中身は大したことなくて、実験フラグの判定を常に「許可」で返すようにDiscord.exeを9バイト書き換えてるだけです。オフセット固定じゃなくて毎回バイナリから探すので、アップデートで配置が変わってもたぶん動きます。

## 使い方

```
amecord patch     # パッチ適用、Discordが起きてたら再起動する
amecord unpatch   # 元に戻す、同じく再起動
amecord dev on    # 開発者パネル(実験/ビルド上書き/Premium Type Override等)を解放
amecord dev off   # 戻す
amecord status    # 状態を見るだけ
```

パッチするときDiscordが起きていたら勝手に終了させて、終わったら起き直します。画面の右下にAmecordの小さいウィジェットが出て、そこから設定フォルダとテーマフォルダを開けます(フォーカスは奪わないのでゲーム中でも邪魔にならないはず)。15秒で勝手に消えます。

`dev on` はバイナリを触らず、クライアント内蔵の開発者オプション設定(`libdiscord.developer_options`)を有効にするだけ。開発者設定に「Premium Type Override」が出るので、そこを Nitro Standard にすると外観のカスタムテーマエディタが使えます(クライアントローカル機能)。

unpatchはサイドカーなしでも動きます。パッチが上書きするのは2つの関数の先頭数バイトだけで、その元のバイトはシグネチャが一致する全てのビルドで同じなので、どのバージョンでpatchしても `unpatch` 一発で戻せます。

exeの場所を変えたいときは `--exe <path>` 。検証用に `--no-kill` と `--no-launch` もあります。

## テーマ

`%LOCALAPPDATA%\DiscordPhoenix\themes\` にカスタムCSSを置く場所を用意してあります(ウィジェットの「テーマフォルダを開く」から開けます)。Phoenixネイティブ版への自動適用は開発中です。まずは `dev on` → 外観のカスタムテーマエディタでどうなるかを試してください。

## ビルド

```
cargo build --release
```

依存クレートなし。Windows x64用です。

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
