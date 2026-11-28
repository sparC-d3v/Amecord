# Amecord

Discordの新クライアント(Phoenix)に出る「This app isn't available for your account」を消すやつ。

中身は大したことなくて、実験フラグの判定を常に「許可」で返すようにDiscord.exeを9バイト書き換えてるだけです。オフセット固定じゃなくて毎回バイナリから探すので、アップデートで配置が変わってもたぶん動きます。

## 使い方

```
amecord patch     # パッチ適用、Discordが起きてたら再起動する
amecord unpatch   # 元に戻す、同じく再起動
amecord status    # 状態を見るだけ
```

パッチするときDiscordが起きていたら勝手に終了させて、終わったら起き直します。元に戻すための記録はDiscord.exeと同じフォルダの `amecord.unpatch` に置いておくので、`unpatch` で完全に元に戻ります。

exeの場所を変えたいときは `--exe <path>` 。検証用に `--no-kill` と `--no-launch` もあります。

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
