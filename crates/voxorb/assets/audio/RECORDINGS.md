# 水声、动物与植被实地录音

下表列出游戏使用的 Freesound 录音。原作者均以 [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) 公开了对应素材。作者链接指向原始发布页，编号链接指向本次剪辑使用的高质量 Vorbis 文件。

| 用途 | 录音 | 作者 | 源文件编号 |
| --- | --- | --- | --- |
| 入水与出水 | Splash | [swordofkings128](https://freesound.org/people/swordofkings128/sounds/398032/) | [398032](https://cdn.freesound.org/previews/398/398032_7586736-hq.ogg) |
| 水面划水与划桨 | Water_Paddle_soft_023.wav | [EpicWizard](https://freesound.org/people/EpicWizard/sounds/316598/) | [316598](https://cdn.freesound.org/previews/316/316598_2291325-hq.ogg) |
| 猪 | pig_short.wav | [titi2](https://freesound.org/people/titi2/sounds/567529/) | [567529](https://cdn.freesound.org/previews/567/567529_311479-hq.ogg) |
| 猪受击 | Angry Pig Oinking | [Jofae](https://freesound.org/people/Jofae/sounds/352698/) | [352698](https://cdn.freesound.org/previews/352/352698_6512973-hq.ogg) |
| 羊与羊受击 | Sheep Baa | [emilyws](https://freesound.org/people/emilyws/sounds/414541/) | [414541](https://cdn.freesound.org/previews/414/414541_6694545-hq.ogg) |
| 牛 | Cow mooing in south of France (Limousin) | [felix.blume](https://freesound.org/people/felix.blume/sounds/163727/) | [163727](https://cdn.freesound.org/previews/163/163727_1661766-hq.ogg) |
| 牛受击 | cows_mooing_mono_4824.wav | [Mystikuum](https://freesound.org/people/Mystikuum/sounds/401636/) | [401636](https://cdn.freesound.org/previews/401/401636_1643758-hq.ogg) |
| 鸡 | Chicken clucking | [Breviceps](https://freesound.org/people/Breviceps/sounds/456803/) | [456803](https://cdn.freesound.org/previews/456/456803_9159316-hq.ogg) |
| 鸡受击 | Chicken Clucking | [Filmscore](https://freesound.org/people/Filmscore/sounds/823065/) | [823065](https://cdn.freesound.org/previews/823/823065_843915-hq.ogg) |
| 鸭 | Ducks Quacking To Each Other | [OwennewO](https://freesound.org/people/OwennewO/sounds/719115/) | [719115](https://cdn.freesound.org/previews/719/719115_11244040-hq.ogg) |
| 鸭受击 | Mallard Duck Quack Flying Away.wav | [WavJunction.com](https://freesound.org/people/WavJunction.com/sounds/456770/) | [456770](https://cdn.freesound.org/previews/456/456770_9514571-hq.ogg) |
| 鹅与鹅受击 | cibolo_geese09.wav | [wjoojoo](https://freesound.org/people/wjoojoo/sounds/204337/) | [204337](https://cdn.freesound.org/previews/204/204337_93137-hq.ogg) |
| 青蛙的四段鸣叫与受击声 | frog croaking field recording | [Garuda1982](https://freesound.org/people/Garuda1982/sounds/428536/) | [428536](https://cdn.freesound.org/previews/428/428536_2061858-hq.ogg) |
| 草茎扯断 | 20131202_plucking grass_ZoomH2nXY.wav | [FolkaHarrie](https://freesound.org/people/FolkaHarrie/sounds/209758/) | [209758](https://cdn.freesound.org/previews/209/209758_3923881-hq.ogg) |
| 草叶扫动 | to cut and drag the grass with a knife and sickle | [hadescolossus](https://freesound.org/people/hadescolossus/sounds/705228/) | [705228](https://cdn.freesound.org/previews/705/705228_8385093-hq.ogg) |
| 树干开裂 | splitting an old tree trunk, close up, one single crack, H6.wav | [Bini_trns](https://freesound.org/people/Bini_trns/sounds/354104/) | [354104](https://cdn.freesound.org/previews/354/354104_6544544-hq.ogg) |
| 树干弯折与撞地 | Big Tree Fall in Forest | [Kinoton](https://freesound.org/people/Kinoton/sounds/494071/) | [494071](https://cdn.freesound.org/previews/494/494071_2247456-hq.ogg) |
| 树冠扫落与枝叶余响 | tree cut crack and fall in forest3 movement not thud.flac | [kyles](https://freesound.org/people/kyles/sounds/637912/) | [637912](https://cdn.freesound.org/previews/637/637912_612689-hq.ogg) |

## 重新剪辑

仓库已包含处理好的音频。只有更改剪辑时才需要把上表的源文件存到同一个目录中，按编号命名，例如 `567529.ogg`。从仓库根目录运行以下命令，将路径换成原始录音所在的目录。

```powershell
uv run crates/voxorb/assets/audio/compose.py --recordings target/foley
```

脚本截取录音片段，混为单声道，滤除低频杂音和尖锐高频，调整音高、响度与首尾渐变，最后写入 32 kHz Ogg Vorbis 文件。受击反应由不同的自然叫声剪辑而成。两种断草声分别混合草叶摩擦和拔草声。倒树声分成树干开裂、树冠扫落和撞地三段，游戏按动画进度触发。省略 `--recordings` 时只重新生成配乐和合成音效。
