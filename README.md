# niri-shift-s

Windows 11 (`Win+Shift+S`) 風の、スクリーンショットと画面録画を統合した niri 向けオーバーレイツールです。

## 機能

- **上部フローティングツールバー**（Windows 11 Snipping Tool 風）
  - **スクリーンショット** / **画面録画** モード切替
  - **Rectangle（領域選択）** / **Full screen（全画面）** モード切替
  - **閉じる（×）** / `Esc` キーでキャンセル
- **スクリーンショット**
  - 起動時に niri の `screenshot-screen` で画面をフリーズキャプチャ
  - ドラッグで選択した領域（または全画面）を `~/Pictures/Screenshots/` に保存し、クリップボード（`wl-copy`）へ自動コピー
- **画面録画**
  - `gpu-screen-recorder` を使い、選択領域またはフルスクリーンをハードウェアエンコード録画
  - 録画中は画面上部にコンパクトな録画インジケーター（経過時間・停止ボタン）を表示
  - 停止後 `~/Videos/Recordings/` に MP4 保存

## ビルド・実行

```bash
nix build
./result/bin/niri-shift-s
```

または直接実行：

```bash
nix run
```

## niri への組み込み例

NixOS 側で `programs.gpu-screen-recorder.enable = true;` を有効にしたうえで、`~/.config/niri/config.kdl` に以下を設定します：

```kdl
binds {
  Mod+Shift+S { spawn "niri-shift-s"; }
}
```
