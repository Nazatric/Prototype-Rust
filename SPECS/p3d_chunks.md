# Pure3D `.p3d` chunk format

Status: **working** — exact-cover walk proven on real files; typed decoders for
geometry, textures, animation, skeletons and world nodes. 93 unit tests in
`prototype-p3d`.

## 1. File header — 12 bytes

```
magic     [u8;4]  "P3D\xff"   (50 33 44 ff)
version   u32 LE  12
file_size u32 LE  exact file length
```

[EVIDENCE: game_data/art.rcf members (`p3d` payloads) and the committed
fixtures in crates/prototype-p3d/tests/fixtures]
[EVIDENCE: crates/prototype-common/src/lib.rs:271 `P3D_MAGIC`,
:crates/prototype-p3d/src/lib.rs (v2 doc)]

## 2. Chunk prelude — 12 bytes, at every level

```
type u32   family / type id
uid  u32   per-instance id (unique within a file in practice)
size u32   TOTAL chunk size counted FROM `type`
```

Validation rule (proven): top-level chunks exactly cover the file —
`12 + Σ size == file_size`.

[EVIDENCE: crates/prototype-p3d/src/lib.rs (`ChunkHeader`, exact-cover walk)]
[EVIDENCE: crates/prototype-p3d/src/lib.rs::tests::boot_strap_chunk_composition]

## 3. Payload families

| type | family | payload after prelude |
|---|---|---|
| `0xFE000000` | classic | `id:u32`, `namelen:u32`, `name:[u8;namelen]`, type-specific data |
| `0x07F00000` | content / GameObject | Pascal strings, u32 fields, optional `"META"` table |
| `0x0001100B` | ShaderProgram | `u8 namelen`, name, `u8 0`, u32s, nested `0x0001100C` children (D3D9 bytecode + source) |
| `0x00011009` | Shader definition | named shader chunk |

[EVIDENCE: crates/prototype-p3d/src/lib.rs (payload table); `frontendshaders.p3d`
= 24 × `0x0001100B` + 12 × `0x00011009`]

## 4. Typed chunk ids in use

Geometry / material (`crates/prototype-p3d/src/geometry.rs`):

| id | meaning |
|---|---|
| `0x00010000` | Shape |
| `0x00010001` | OldShape (skinned) |
| `0x00010003` | BoundBox |
| `0x00010004` | BoundSphere |
| `0x0001000D` | BonePalette |
| `0x00010012` | VertexBuffer |
| `0x00010013` | IndexBuffer |
| `0x00010014` | PrimitiveGroup |
| `0x00010020` | Mesh |
| `0x00010021` | ShapeInfo |
| `0x00019000` | Texture |
| `0x00019002` | ImageData — embeds a complete DDS file |
| `0x00019003` | ImageSourcePath |
| `0x00019006` | Image |
| `0x00011015` | Shader |
| `0x00011009` | ShaderInstance |
| `0x00023000` | Material |

`0x2C929929` is the PrimitiveGroup descriptor hash; `0x00020001` the buffer
magic; Texture version `14000`; 8 vertex layouts decoded.

[EVIDENCE: crates/prototype-p3d/src/geometry.rs constants + tests]

Animation (`anim.rs`): `0x00121000` AnimTrack, `0x00121001` AnimGroup,
`0x00121002` AnimGroupList, `0x00121006/7` AnimSize(+Entry),
`0x02F00000` opaque, `0x00121400..02` region header/region/tail, interpolation
chunk `0x00121110`, curves `0x00121100..05` and packed variants
`0x00121112/14/18/19`.

[EVIDENCE: crates/prototype-p3d/src/anim.rs constants; animation decoded against
`anim_alex_loco_run_n.p3d` fixture]

Skeleton (`skin.rs`): `0x00023000` Skeleton, `0x00023001` Joint,
`0x00023002` Partition, `0x00023003` Target; `0x00010001` OldShape,
`0x0001000D` BonePalette.

[EVIDENCE: crates/prototype-p3d/src/skin.rs constants; fixtures
`skeleton_alex_reg_body.p3d`, `old_skinned_alex_left_arm.p3d`]

World (`world.rs`): `0x07F00000` GameObject, `0x00124000` NodeTransform,
`0x07020000` Collision.

[EVIDENCE: crates/prototype-p3d/src/world.rs constants]

## 5. Textures (what is actually decoded)

`art.rcf` holds **4 775** Texture chunks: DXT1 `2 017`, DXT5 `2 729`, DXT3
`11`. The `0x00019002` ImageData chunk carries a **complete DDS file**
(128-byte header + blocks); the byte length is exact on `4 765/4 765` decoded
chunks. 8 textures carry a `0xFFFFFFFF` fourcc and fail closed (unknown
format). CPU decoders for BC1/BC2/BC3 live in
`prototype-render/src/dxt.rs`.

[EVIDENCE: PROGRESS block 16 corpus walk over game_data/art.rcf]
[EVIDENCE: crates/prototype-render/src/dxt.rs `decode_bc1/bc2/bc3`]

**Not done yet:** runtime `TEXTURE_COMPRESSION_BC` feature check and the
ASTC/ETC2 disk cache for Mali/Xclipse (Phase 3, tasks `P3-01..03`).

## 6. `.p3d.rz` payloads

Compressed members use the same RZ wrapper as the archives (see
`SPECS/rcf_format.md` §4). Decompression is done by
`prototype_rcf::payload_decompressed` before P3D parsing; the
`fe_textbible.p3d.rz` (304 641 B) loads this way on device.

[EVIDENCE: crates/prototype-rcf/src/rz.rs; crates/prototype-android/src/member_stream.rs]
