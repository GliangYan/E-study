# 语言通向世界的阶梯

首页从 [World.tsx](../../web/src/pages/home/world/World.tsx) 按需加载 Three.js。成品随前端发布，运行时不依赖 Blender 或第三方生成服务。[资源署名与许可](../../web/public/world/credits.txt) 列出了地球贴图、银河全景和岩石的来源。

## 单独精修一块岩石

四个模型来自同一份 Poly Haven Boulder 01 扫描网格。编号 0 至 3 对应单词学习、单词复习、情景对话、学习统计。修改 [prepare_rock.py](prepare_rock.py) 的 CUTS 以调整朝向、高度、进深、错切量和面数预算。上表面压平，下半部保留原扫描断层，减面前后检查是否闭合。

在仓库根目录执行以下命令。Node 24 和 Blender 5.3.1 已验证。若已安装工具依赖可跳过第一行。fetch.mjs 使用 curl，仅下载缺失或无法通过 SHA-256 校验的源文件。

```sh
npm ci --prefix tools/world
node tools/world/fetch.mjs
BLENDER=/Applications/Blender.app/Contents/MacOS/Blender
CACHE=tools/world/.cache
"$BLENDER" -b -t 4 --factory-startup --python-exit-code 1 \
  -P tools/world/prepare_rock.py -- "$CACHE/boulder_01/source.gltf" "$CACHE/raw" 0
node tools/world/pack.mjs "$CACHE/raw" web/public/world 0
```

两个命令末尾的编号可换成需要更新的编号列表。pack.mjs 在 Meshopt 压缩和量化后回读 GLB，检查索引和 UV。四个模型约 11 万三角面，共用独立的 1K 颜色、OpenGL 法线与 AO/粗糙度/金属度贴图。单独打开 GLB 不包含网页材质。旧版 build.py 和 preview.png 仅供历史对照，旧脚本只输出到 .cache/legacy。

## 场景调校

[config.ts](../../web/src/pages/home/world/config.ts) 集中管理镜头、光照、散射、轨道、阶梯、时间和渲染预算。调整这些参数无需运行 Blender。

- planet.ts 和 shaders.ts 处理地表、独立云层和大气壳。太阳方向与 lighting.ts 共用。地球自转 120 秒一周，云层 150 秒一周。
- space.ts 使用 ESO/S. Brunier 的全天银河实拍全景。保留网页署名和许可链接。轨迹与岩石共用 orbitPoint，展开时逐渐淡出。
- camera.ts 管理同一个 PerspectiveCamera 与 OrbitControls。阶梯锚点只由预设导航镜头定义，平移和环绕不会挪动锚点。orbit.ts 和 staircase.ts 计算轨道与绕开球面的展开路径。
- stateMachine.ts 保存公转相位、空闲时间和转场进度。interaction.ts 处理手势和射线拾取，地球会挡住背后的岩石。点击后 0.8 秒进入已有路由。
- assets.ts 加载 Meshopt、KTX2 与 JPEG。performance.ts 动态调整像素预算。低配关闭 Bloom，暂停或减少动态效果时直接显示阶梯。WebGL 不可用时保留文字入口和今日任务。

## 银河背景

[galaxy.ts](../../web/src/pages/home/world/galaxy.ts) 使用 ESO/S. Brunier 的 4096 × 2048 全景。最大纹理尺寸不足 4096 的设备使用 2048 × 1024 版本。背景随视线旋转，只有较近的尘粒接受相机平移。深蓝和冷青色气体由照片的不同细节层调色得到，暖色取自照片中的偏红区域。背景不作为模型的环境光。

在 config.ts 的 settings.sky 内单独调整以下参数。无需改变全局曝光、灯光或 Bloom。

| 参数 | 含义 |
| --- | --- |
| brightness | 背景整体亮度倍率 |
| exposure | 银河照片与气体的曝光补偿，单位为 EV |
| saturation | 银河色彩饱和度，0 为灰度，1 为完整调色 |
| nebula | 气体与暗尘带的颜色强度 |
| starDensity | 增强的亮星比例，范围 0 至 1，按局部对比度排序 |
| particles | 三维近景尘粒总数 |
| rotation | 全天球 X、Y、Z 旋转弧度，按 ZXY 顺序应用 |

更换银河照片时才需要重新提取亮点。安装上方工具依赖后，在仓库根目录运行 `node tools/world/stars.mjs`。脚本从 4K 照片提取最多 8000 个局部峰值，每条记录包含两个小端 16 位像素坐标及各 1 字节的对比度和色调。stars.bin 是渲染数据，不是天文测量星表。若加载失败，全天照片与尘粒仍会显示。

## 镜头与操作

- IDLE 下相机约 260 秒环绕一周。普通鼠标移动超过 7 像素后短暂等待 180 毫秒，期间按下或滚轮会取消展开意图。
- EXPLORE 下左键或单指环绕，右键平移，滚轮向指针缩放，双指平移和缩放。OrbitControls 使用世界竖直轴，允许俯仰至两极，保持地平线稳定。平移和最近距离有限制，以免穿入核心模型。拖拽和缩放不会选择模块。松手后的普通移动延长探索时间。
- 在探索状态点击“展开阶梯”或用 Tab 聚焦底部的学习入口即可进入 NAVIGATION。可直接从岩石文字开始拖拽以重新探索。悬停、按住或聚焦入口时暂停倒计时。空闲 10 秒后平滑返回 IDLE。右上角的重置按钮也可以主动回正。
- 除了用户主动暂停和系统减少动态效果，地球和云层的时钟独立于相机与阶梯过渡。

在 web 目录运行 `npm test -- src/pages/home/world/motion.test.ts`。浏览器验证时，分别观察展示状态、展开阶梯、旋转到夜侧、返回中断、触控和键盘入口。
