<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Speech-model ONNX op inventory vs the kernel inference executor

Fact file for the speech THINK r2 (`docs/THINK-2026-12-13-ot126-speech.md` §4a), 2026-12-13. Each model file was
fetched with `curl` from the revision named below and parsed only, with the `onnx` package 1.23.2 (`python3 -I`);
nothing in the downloads was run. The parse scripts aren't committed; re-running them is slice S2's job.

## 1. Our executor's op set (general graph route)

The vocabulary is `OpKind` in `kernel/src/ai/ops/mod.rs:38-55`, which has 16 variants. Per-op validation for the general route is in
`kernel/src/ai/exec_ops.rs:32-102`, and execution goes through `ops::dispatch` in `kernel/src/ai/ops/mod.rs:105-183`.

| OpKind | General route? | Constraint (source) |
|---|---|---|
| Identity, Relu | yes | 1 input, F32, any shape (`exec_ops.rs:33-37`) |
| Softmax | yes | F32, any rank, **last axis only** (`exec_ops.rs:33`; `ops/mod.rs:1049-1050` "Softmax over last axis") |
| Gelu | yes | F32; **tanh approximation** `x*0.5*(1+tanh(sqrt(2/pi)(x+0.044715x^3)))` (`ops/mod.rs:1096-1097`), not the erf form |
| Reshape | yes | **1 input** (no runtime shape tensor); the target is the model's declared IO shape for the output value, else unchanged; element count must match (`exec_ops.rs:38-45`, `io_shape_for_value` `:106-113`) |
| Transpose | yes | F32, **rank 2 only**, swaps the two dims, no `perm` (`exec_ops.rs:46-52`; `ops/mod.rs:214-236`) |
| Add, Mul | yes | F32 x F32, **both rank 2**; broadcasts only per dim where one side is 1 (`exec_ops.rs:53-59`, `broadcast_shape` `:188-194`, `broadcast_dim` `:196-206`) |
| Matmul | yes | F32, **rank 2 x rank 2**, no batching (`exec_ops.rs:60-71`; `ops/mod.rs:781-787`) |
| LayerNorm | yes | 1 or 3 inputs (gamma/beta), last axis, **fixed eps = 1e-5** (`exec_ops.rs:72-80`; `ops/mod.rs:1125-1136`) |
| RmsNorm | yes | 1 or 2 inputs, last axis, fixed eps 1e-5 (`exec_ops.rs:81-88`; `ops/mod.rs:1206-1207`) |
| Embedding | yes | **I32 rank-1 indices** into an F32 rank-2 table; output [seq, dim] (`exec_ops.rs:89-97`; `ops/mod.rs:816-826`) |
| Silu, Swiglu, Rope, GqaAttention | **no** (rejected with `UnsupportedOp`) | `exec_ops.rs:98-100`. Their kernels exist in `ops::dispatch` (`ops/mod.rs:148-165`) for the separate real-LM path. The accel back-ends reject them in the same way (`drivers/accel/accel_sim.rs:716`, `drivers/accel/virtio_accel.rs:1154`) |

Across all ops the dtype is F32 only, apart from the I32 Embedding index (`require_f32` `exec_ops.rs:146`). There is no INT64,
no bool, no control flow, and no rank above 2 for Transpose, Matmul, Add or Mul.

Other files in `kernel/src/ai/ops/` (none of them is an `OpKind`, so none is reachable from a graph):
- `gdn.rs`: Gated-DeltaNet helpers for Qwen3.5: `gdn_recurrent_step` `:57`, **`gdn_causal_conv1d_update` `:215`** (a single-token
  depthwise conv1d with a rolling state, followed by SiLU), `gdn_l2norm` `:284`, `gdn_rmsnorm_gated` `:311` and the layer drivers `:451-515`.
  This is the only convolution code in the kernel's AI ops. It is depthwise only, decode-step only and fused with SiLU.
- `q4_k.rs`: Q4_K dequantisation (`dequantize_q4_k` `:21`). This is GGUF k-quant, not ONNX QDQ.
- `qk_matmul.rs`: GGUF quantised dot products and matmul (Q4_K/Q5_0/Q5_K/Q6_K/Q8_0 against Q8_K/Q8_0, `matmul_q4_k_q8_k` `:802`,
  with AVX2/VNNI selection). None of it maps onto ONNX `MatMulInteger` or `DynamicQuantizeLinear` semantics.
- `soft_f32.rs`: software IEEE f32 math: add, mul, sub, div, sqrt, rsqrt, exp, tanh, ln, sin, cos, fmax and fmin (`:135-772`). These are
  scalar building blocks for the ops above, not graph ops. They would make Sqrt, Exp, Sin, Cos, Tanh, Div and Sub cheap to add.

## 2. Model choices and what could not be used

- **Moonshine Tiny (English).** The official streaming tiny is in `moonshine-ai/moonshine-streaming` @ `da30bae714913eb0057e733bccb4700104afb1b0`
  under `onnx/tiny/`, but only as **`.ort` (ORT format)**: `frontend.ort`, `encoder.ort`, `adapter.ort`, `cross_kv.ort`, `decoder.ort`,
  `decoder_kv.ort`. Only `ten-vad.onnx` there is plain ONNX. Only `onnx/medium/` has `.onnx` twins. Following the brief, the `.ort` files were **skipped**.
  `UsefulSensors/moonshine-streaming-tiny` and `moonshine-ai/moonshine-streaming-tiny` (@ `f8e9dfd8...`) hold safetensors only.
  `onnx-community/moonshine-streaming-tiny-ONNX` does not exist (the HF API answered "Invalid username or password", which is HF's reply for a missing repo).
  **So the primary inventory is the non-streaming tiny**: `onnx-community/moonshine-tiny-ONNX`, fp32 `encoder_model.onnx` and `decoder_model_merged.onnx`.
  `UsefulSensors/moonshine` @ `48b4e427...` also has non-streaming tiny ONNX (`onnx/merged/tiny/float/*`, `onnx/tiny/*.onnx`), which was not parsed.
  As a **supplement** I parsed a third-party streaming-tiny ONNX export, `felixem/moonshine-streaming-tiny-optimized`. It is not from Useful Sensors
  or Moonshine AI, and only its graph files were downloaded (the weights are in `.onnx.data`, which was not fetched). It is counted separately.
- **Zipformer en-20M.** The primary inventory is **fp32**. The int8 files were also parsed (supplement) to show the quantised ops.
- **Whisper tiny.en.** fp32 `encoder_model.onnx` and `decoder_model_merged.onnx`.
- **Kokoro-82M v1.0.** fp32 **`model.onnx`** (not `model_quantized.onnx`).

Merged decoders (Moonshine, Whisper): the top level is one `If` node, and each branch is a full decoder. One branch reads the past KV cache and
the other builds it. **Node counts below include both branches**, so a single decode step runs about half of them (per-branch counts are in §3).
Optimum's convention is that `then_branch` is the with-cache path. That is inferred here from `then_branch` having fewer MatMuls (no cross-attention K/V projection) and was not checked further.

## 3. Per model and graph: provenance and op counts

### Moonshine tiny (non-streaming), onnx-community/moonshine-tiny-ONNX

Revision: `a6da1241cd305dcd64eab1edbd615f2bb9aabb95`

#### `onnx/encoder_model.onnx`

- URL: `https://huggingface.co/onnx-community/moonshine-tiny-ONNX/resolve/a6da1241cd305dcd64eab1edbd615f2bb9aabb95/onnx/encoder_model.onnx`
- Size: 30,882,331 bytes; SHA-256 `cbbf580f703b2af2137e0f6d14cd87f31cc67bd858bfd8715403a9489982d1a5`
- IR 7; opsets: ai.onnx 14; producer: pytorch 2.5.1
- External data: no (weights inline); quantized ops: none
- Inputs: `input_values` [batch_size,num_samples] FLOAT
- Total nodes (including subgraphs): 554

| op_type | nodes |
|---|---|
| Mul | 66 |
| Slice | 60 |
| Add | 58 |
| Concat | 55 |
| MatMul | 49 |
| Unsqueeze | 41 |
| Reshape | 39 |
| Transpose | 32 |
| ReduceMean | 26 |
| Div | 21 |
| Shape | 20 |
| Gather | 13 |
| Pow | 13 |
| Sqrt | 13 |
| Sub | 13 |
| Neg | 12 |
| Erf | 8 |
| Softmax | 6 |
| Conv | 3 |
| Cast | 1 |
| Cos | 1 |
| InstanceNormalization | 1 |
| Range | 1 |
| Sin | 1 |
| Tanh | 1 |

#### `onnx/decoder_model_merged.onnx`

- URL: `https://huggingface.co/onnx-community/moonshine-tiny-ONNX/resolve/a6da1241cd305dcd64eab1edbd615f2bb9aabb95/onnx/decoder_model_merged.onnx`
- Size: 78,227,550 bytes; SHA-256 `4131cef00b62942e9cdef691101f2cc7dbbcd828d71eee8c6c46c28fd051d6cb`
- IR 9; opsets: ai.onnx 14; producer: optimum-onnx
- External data: no (weights inline); quantized ops: none
- Inputs: `input_ids` [batch_size,decoder_sequence_length] INT64; `encoder_hidden_states` [batch_size,encoder_sequence_length,288] FLOAT; `past_key_values.0.decoder.key` [batch_size,8,past_decoder_sequence_length,36] FLOAT; `past_key_values.0.decoder.value` [batch_size,8,past_decoder_sequence_length,36] FLOAT; ... (27 inputs total, the rest are KV-cache/state tensors)
- Total nodes (including subgraphs): 1879; nodes inside If branches: 1878

| op_type | nodes |
|---|---|
| Unsqueeze | 214 |
| Slice | 182 |
| Concat | 176 |
| MatMul | 160 |
| Mul | 160 |
| Add | 137 |
| Shape | 115 |
| Reshape | 112 |
| Transpose | 112 |
| Sqrt | 110 |
| ReduceMean | 76 |
| Gather | 67 |
| Div | 62 |
| Pow | 38 |
| Sub | 38 |
| Cast | 28 |
| Neg | 24 |
| Softmax | 24 |
| Constant | 12 |
| Sigmoid | 12 |
| Range | 4 |
| ConstantOfShape | 2 |
| Cos | 2 |
| Equal | 2 |
| Expand | 2 |
| Greater | 2 |
| Sin | 2 |
| Where | 2 |
| If | 1 |
| Trilu | 1 |

### sherpa-onnx streaming Zipformer en-20M, csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17 (fp32)

Revision: `d42f2d9f7ca24806fb667456a18a9f1b60f70d16`

#### `encoder-epoch-99-avg-1.onnx`

- URL: `https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/encoder-epoch-99-avg-1.onnx`
- Size: 88,804,590 bytes; SHA-256 `f77a22f4ff94604e1afb2aeb13504d7699363528c047c97d3436087c95c9b659`
- IR 7; opsets: ai.onnx 13; producer: pytorch 1.13.1
- External data: no (weights inline); quantized ops: none
- Inputs: `x` [N,39,80] FLOAT; `cached_len_0` [2,N] INT64; `cached_len_1` [2,N] INT64; `cached_len_2` [2,N] INT64; ... (36 inputs total, the rest are KV-cache/state tensors)
- Total nodes (including subgraphs): 4046

| op_type | nodes |
|---|---|
| Constant | 1404 |
| Unsqueeze | 471 |
| Add | 301 |
| Gather | 251 |
| Concat | 229 |
| Mul | 212 |
| Shape | 185 |
| MatMul | 162 |
| Reshape | 124 |
| Transpose | 123 |
| Slice | 99 |
| Sub | 93 |
| Sigmoid | 73 |
| Conv | 63 |
| Cast | 60 |
| Range | 30 |
| Neg | 20 |
| Split | 20 |
| Softmax | 15 |
| ConstantOfShape | 14 |
| Expand | 14 |
| CumSum | 10 |
| GatherElements | 10 |
| Pow | 10 |
| Reciprocal | 10 |
| ReduceMean | 10 |
| ReduceSum | 10 |
| Tile | 10 |
| Div | 5 |
| Equal | 4 |
| Where | 4 |

#### `decoder-epoch-99-avg-1.onnx`

- URL: `https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/decoder-epoch-99-avg-1.onnx`
- Size: 2,092,272 bytes; SHA-256 `45a7f940ecfb53d89fa270ad11b88b961e53a317203eb24b1c8e95ed208b0f30`
- IR 7; opsets: ai.onnx 13; producer: pytorch 1.13.1
- External data: no (weights inline); quantized ops: none
- Inputs: `y` [N,2] INT64
- Total nodes (including subgraphs): 9

| op_type | nodes |
|---|---|
| Transpose | 2 |
| Cast | 1 |
| Constant | 1 |
| Conv | 1 |
| Gather | 1 |
| Gemm | 1 |
| Relu | 1 |
| Squeeze | 1 |

#### `joiner-epoch-99-avg-1.onnx`

- URL: `https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/joiner-epoch-99-avg-1.onnx`
- Size: 1,026,462 bytes; SHA-256 `343e17dffa4f386ca206e00d3c406908f68f473c3d35968d6c3cddd5b8559a94`
- IR 7; opsets: ai.onnx 13; producer: pytorch 1.13.1
- External data: no (weights inline); quantized ops: none
- Inputs: `encoder_out` [N,512] FLOAT; `decoder_out` [N,512] FLOAT
- Total nodes (including subgraphs): 3

| op_type | nodes |
|---|---|
| Add | 1 |
| Gemm | 1 |
| Tanh | 1 |

### Whisper tiny.en, onnx-community/whisper-tiny.en

Revision: `794207fec2761281fe63a23a94b7e9f53a4efbc1`

#### `onnx/encoder_model.onnx`

- URL: `https://huggingface.co/onnx-community/whisper-tiny.en/resolve/794207fec2761281fe63a23a94b7e9f53a4efbc1/onnx/encoder_model.onnx`
- Size: 32,904,992 bytes; SHA-256 `8c361b9430a5ef6619ee64b7fe06c725df19f36d508cc8b847064b34a888a3fe`
- IR 7; opsets: ai.onnx 14; producer: pytorch 2.3.0
- External data: no (weights inline); quantized ops: none
- Inputs: `input_features` [batch_size,feature_size,encoder_sequence_length] FLOAT
- Total nodes (including subgraphs): 495

| op_type | nodes |
|---|---|
| Constant | 164 |
| Add | 53 |
| Unsqueeze | 44 |
| Concat | 32 |
| MatMul | 32 |
| Reshape | 32 |
| Mul | 29 |
| Transpose | 21 |
| ReduceMean | 18 |
| Div | 15 |
| Pow | 9 |
| Sqrt | 9 |
| Sub | 9 |
| Gather | 8 |
| Shape | 8 |
| Erf | 6 |
| Softmax | 4 |
| Conv | 2 |

#### `onnx/decoder_model_merged.onnx`

- URL: `https://huggingface.co/onnx-community/whisper-tiny.en/resolve/794207fec2761281fe63a23a94b7e9f53a4efbc1/onnx/decoder_model_merged.onnx`
- Size: 118,552,291 bytes; SHA-256 `33581ce4a48f9a59dad036a3939a24f290e0756e05387b977fe6f613460b495e`
- IR 9; opsets: ai.onnx 14; producer: optimum-onnx
- External data: no (weights inline); quantized ops: none
- Inputs: `input_ids` [batch_size,decoder_sequence_length] INT64; `encoder_hidden_states` [batch_size,encoder_sequence_length / 2,384] FLOAT; `past_key_values.0.decoder.key` [batch_size,6,past_decoder_sequence_length,64] FLOAT; `past_key_values.0.decoder.value` [batch_size,6,past_decoder_sequence_length,64] FLOAT; ... (19 inputs total, the rest are KV-cache/state tensors)
- Total nodes (including subgraphs): 1820; nodes inside If branches: 1819

| op_type | nodes |
|---|---|
| Constant | 638 |
| Unsqueeze | 205 |
| Add | 153 |
| Concat | 141 |
| Reshape | 132 |
| MatMul | 106 |
| Mul | 75 |
| Transpose | 74 |
| ReduceMean | 52 |
| Shape | 45 |
| Gather | 44 |
| Div | 34 |
| Sub | 27 |
| Pow | 26 |
| Sqrt | 26 |
| Softmax | 16 |
| Erf | 8 |
| Slice | 4 |
| Cast | 3 |
| ConstantOfShape | 2 |
| Squeeze | 2 |
| Where | 2 |
| Equal | 1 |
| Expand | 1 |
| If | 1 |
| Less | 1 |
| Range | 1 |

### Kokoro-82M v1.0, onnx-community/Kokoro-82M-v1.0-ONNX (fp32 model.onnx)

Revision: `1939ad2a8e416c0acfeecc08a694d14ef25f2231`

#### `onnx/model.onnx`

- URL: `https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/1939ad2a8e416c0acfeecc08a694d14ef25f2231/onnx/model.onnx`
- Size: 325,532,232 bytes; SHA-256 `8fbea51ea711f2af382e88c833d9e288c6dc82ce5e98421ea61c058ce21a34cb`
- IR 9; opsets: ai.onnx 20; producer: pytorch 2.6.0
- External data: no (weights inline); quantized ops: none
- Inputs: `input_ids` [1,sequence_length] INT64; `style` [1,256] FLOAT; `speed` [1] FLOAT
- Total nodes (including subgraphs): 2463

| op_type | nodes |
|---|---|
| Add | 441 |
| Mul | 315 |
| Unsqueeze | 192 |
| Slice | 170 |
| ReduceMean | 130 |
| Gather | 121 |
| MatMul | 102 |
| Div | 94 |
| Sqrt | 90 |
| Transpose | 89 |
| Conv | 88 |
| Gemm | 73 |
| Shape | 73 |
| Concat | 72 |
| Sub | 68 |
| Pow | 62 |
| Reshape | 61 |
| Sin | 51 |
| LayerNormalization | 31 |
| LeakyRelu | 28 |
| Cast | 18 |
| Tanh | 13 |
| Softmax | 12 |
| Where | 7 |
| ConstantOfShape | 6 |
| ConvTranspose | 6 |
| LSTM | 6 |
| Resize | 6 |
| Expand | 5 |
| Squeeze | 5 |
| Equal | 4 |
| Greater | 3 |
| CumSum | 2 |
| Less | 2 |
| Pad | 2 |
| Range | 2 |
| And | 1 |
| Atan | 1 |
| Clip | 1 |
| Cos | 1 |
| Exp | 1 |
| Floor | 1 |
| GreaterOrEqual | 1 |
| NonZero | 1 |
| ReduceSum | 1 |
| Round | 1 |
| STFT | 1 |
| ScatterND | 1 |
| Sigmoid | 1 |

### [Supplementary] Zipformer en-20M int8, same repo

Revision: `d42f2d9f7ca24806fb667456a18a9f1b60f70d16`

#### `encoder-epoch-99-avg-1.int8.onnx`

- URL: `https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/encoder-epoch-99-avg-1.int8.onnx`
- Size: 42,845,182 bytes; SHA-256 `3810755ce7c3ab26b42a8bcf39d191308fa27fb0f53358823ba46141d03b7eb3`
- IR 7; opsets: ai.onnx 13, com.microsoft.experimental 1, ai.onnx.ml 3, ai.onnx.training 1, com.microsoft 1, com.ms.internal.nhwc 18, ai.onnx.preview.training 1, com.microsoft.nchwc 1, org.pytorch.aten 1; producer: onnx.quantize 0.1.0
- External data: no (weights inline); quantized ops: DynamicQuantizeLinear, MatMulInteger
- Inputs: `x` [N,39,80] FLOAT; `cached_len_0` [2,N] INT64; `cached_len_1` [2,N] INT64; `cached_len_2` [2,N] INT64; ... (36 inputs total, the rest are KV-cache/state tensors)
- Total nodes (including subgraphs): 2774

| op_type | nodes |
|---|---|
| Mul | 432 |
| Unsqueeze | 343 |
| Add | 291 |
| Gather | 251 |
| Concat | 199 |
| Cast | 142 |
| Reshape | 124 |
| Transpose | 123 |
| MatMulInteger | 122 |
| DynamicQuantizeLinear | 117 |
| Shape | 100 |
| Slice | 99 |
| Sub | 83 |
| Sigmoid | 73 |
| Conv | 63 |
| MatMul | 40 |
| Range | 30 |
| Neg | 20 |
| Split | 20 |
| Softmax | 15 |
| CumSum | 10 |
| GatherElements | 10 |
| Pow | 10 |
| Reciprocal | 10 |
| ReduceMean | 10 |
| ReduceSum | 10 |
| Tile | 10 |
| Div | 5 |
| Equal | 4 |
| Expand | 4 |
| Where | 4 |

#### `decoder-epoch-99-avg-1.int8.onnx`

- URL: `https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/decoder-epoch-99-avg-1.int8.onnx`
- Size: 539,499 bytes; SHA-256 `21e2a2acd961b3ac72f55be2f10f1a285e1b0b0ba010d7c0b6eab141411b163c`
- IR 7; opsets: ai.onnx 13, com.microsoft.experimental 1, ai.onnx.ml 3, ai.onnx.training 1, com.microsoft 1, com.ms.internal.nhwc 18, ai.onnx.preview.training 1, com.microsoft.nchwc 1, org.pytorch.aten 1; producer: onnx.quantize 0.1.0
- External data: no (weights inline); quantized ops: DequantizeLinear, DynamicQuantizeLinear, MatMulInteger
- Inputs: `y` [N,2] INT64
- Total nodes (including subgraphs): 13

| op_type | nodes |
|---|---|
| Mul | 2 |
| Transpose | 2 |
| Add | 1 |
| Cast | 1 |
| Conv | 1 |
| DequantizeLinear | 1 |
| DynamicQuantizeLinear | 1 |
| Gather | 1 |
| MatMulInteger | 1 |
| Relu | 1 |
| Squeeze | 1 |

#### `joiner-epoch-99-avg-1.int8.onnx`

- URL: `https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17/resolve/d42f2d9f7ca24806fb667456a18a9f1b60f70d16/joiner-epoch-99-avg-1.int8.onnx`
- Size: 259,572 bytes; SHA-256 `e085d73b593cf9b0707f370dbd656d58327d3fe36d80d849202ef81df02cb01e`
- IR 7; opsets: ai.onnx 13, com.microsoft.experimental 1, ai.onnx.ml 3, ai.onnx.training 1, com.microsoft 1, com.ms.internal.nhwc 18, ai.onnx.preview.training 1, com.microsoft.nchwc 1, org.pytorch.aten 1; producer: onnx.quantize 0.1.0
- External data: no (weights inline); quantized ops: DynamicQuantizeLinear, MatMulInteger
- Inputs: `encoder_out` [N,512] FLOAT; `decoder_out` [N,512] FLOAT
- Total nodes (including subgraphs): 8

| op_type | nodes |
|---|---|
| Add | 2 |
| Mul | 2 |
| Cast | 1 |
| DynamicQuantizeLinear | 1 |
| MatMulInteger | 1 |
| Tanh | 1 |

### [Supplementary, unofficial] Moonshine streaming tiny, felixem/moonshine-streaming-tiny-optimized (fp32 graph files only; .onnx.data weights not downloaded)

Revision: `2f5c1d8368ced5192141d8ea318fb9a4a16073ca`

#### `onnx/encoder_model.onnx`

- URL: `https://huggingface.co/felixem/moonshine-streaming-tiny-optimized/resolve/2f5c1d8368ced5192141d8ea318fb9a4a16073ca/onnx/encoder_model.onnx`
- Size: 699,936 bytes; SHA-256 `de20c3c602636498980194646bbc87b219c74c5d8eaa769ff8328da0929f7d05`
- IR 10; opsets: ai.onnx 20; producer: pytorch 2.11.0+cu130
- External data: yes (weights in a separate .onnx.data file, not downloaded); quantized ops: none
- Inputs: `input_values` [batch,audio_len] FLOAT; `attention_mask` [batch,audio_len] INT64
- Total nodes (including subgraphs): 355

| op_type | nodes |
|---|---|
| MatMul | 49 |
| Reshape | 45 |
| Add | 33 |
| Transpose | 32 |
| Mul | 31 |
| Concat | 22 |
| Slice | 18 |
| LayerNormalization | 13 |
| And | 11 |
| Shape | 9 |
| Cast | 8 |
| Where | 8 |
| Unsqueeze | 7 |
| Gelu | 6 |
| IsNaN | 6 |
| Softmax | 6 |
| Expand | 5 |
| Less | 5 |
| Conv | 4 |
| Div | 4 |
| Squeeze | 4 |
| Range | 3 |
| Sub | 3 |
| Greater | 2 |
| GreaterOrEqual | 2 |
| Or | 2 |
| Pad | 2 |
| ReduceMean | 2 |
| Sigmoid | 2 |
| Asinh | 1 |
| Equal | 1 |
| GatherND | 1 |
| Max | 1 |
| Mod | 1 |
| Neg | 1 |
| Not | 1 |
| Pow | 1 |
| ReduceSum | 1 |
| Sign | 1 |
| Sqrt | 1 |

#### `onnx/decoder_model.onnx`

- URL: `https://huggingface.co/felixem/moonshine-streaming-tiny-optimized/resolve/2f5c1d8368ced5192141d8ea318fb9a4a16073ca/onnx/decoder_model.onnx`
- Size: 1,133,251 bytes; SHA-256 `740bad720c0f5c9a85d136e8dcf663ae1e0c1983d08b02fd16c72f319cc412ed`
- IR 10; opsets: ai.onnx 20; producer: pytorch 2.11.0+cu130
- External data: yes (weights in a separate .onnx.data file, not downloaded); quantized ops: none
- Inputs: `decoder_input_ids` [1,1] INT64; `encoder_hidden_states` [1,frame_len,320] FLOAT
- Total nodes (including subgraphs): 563

| op_type | nodes |
|---|---|
| MatMul | 85 |
| Reshape | 84 |
| Slice | 66 |
| Mul | 60 |
| Transpose | 60 |
| Add | 55 |
| Concat | 37 |
| Unsqueeze | 24 |
| LayerNormalization | 19 |
| Where | 13 |
| IsNaN | 12 |
| Neg | 12 |
| Softmax | 12 |
| Shape | 7 |
| Sigmoid | 6 |
| Split | 6 |
| Gather | 2 |
| Expand | 1 |
| Range | 1 |
| Squeeze | 1 |

#### `onnx/decoder_with_past_model.onnx`

- URL: `https://huggingface.co/felixem/moonshine-streaming-tiny-optimized/resolve/2f5c1d8368ced5192141d8ea318fb9a4a16073ca/onnx/decoder_with_past_model.onnx`
- Size: 1,163,100 bytes; SHA-256 `f5291822f80aa9b76a7c2511290a6edb54a256e7ca7ae4fd93e7213f63ae80ca`
- IR 10; opsets: ai.onnx 20; producer: pytorch 2.11.0+cu130
- External data: yes (weights in a separate .onnx.data file, not downloaded); quantized ops: none
- Inputs: `decoder_input_ids` [1,1] INT64; `encoder_hidden_states` [1,frame_len,320] FLOAT; `past_0_self_key` [1,8,past_kv_len,40] FLOAT; `past_0_self_value` [1,8,past_kv_len,40] FLOAT; ... (26 inputs total, the rest are KV-cache/state tensors)
- Total nodes (including subgraphs): 613

| op_type | nodes |
|---|---|
| Slice | 86 |
| Reshape | 75 |
| MatMul | 74 |
| Concat | 63 |
| Mul | 60 |
| Add | 56 |
| Transpose | 49 |
| Unsqueeze | 32 |
| LayerNormalization | 19 |
| Shape | 14 |
| Where | 14 |
| Identity | 12 |
| IsNaN | 12 |
| Neg | 12 |
| Softmax | 12 |
| Sigmoid | 6 |
| Split | 6 |
| Expand | 4 |
| Cast | 1 |
| Cos | 1 |
| Gather | 1 |
| LessOrEqual | 1 |
| Range | 1 |
| Sin | 1 |
| Squeeze | 1 |

Per-branch node counts of the merged decoders (from `detail.txt`):
- Moonshine `decoder_model_merged.onnx`: else_branch 956 nodes (MatMul 86), then_branch 922 nodes (MatMul 74), plus the `If` itself.
- Whisper `decoder_model_merged.onnx`: else_branch 1010 nodes (Constant 359, MatMul 57), then_branch 809 nodes (Constant 279, MatMul 49), plus the `If`.

### Shapes and other notes per model
- **Moonshine tiny:** dynamic `batch_size`, `num_samples` (raw 16 kHz audio into the encoder), `decoder_sequence_length` and the cache lengths.
  The encoder front end is 3 Conv1d (k=127 s=64, k=7 s=3, k=3 s=2), then GroupNorm lowered to `InstanceNormalization`, then Tanh, then the conv stack.
  RoPE is built from Sin/Cos/Neg/Slice/Concat, GELU is the exact Erf form (8 Erf), LayerNorm is decomposed (ReduceMean/Sub/Pow/Sqrt/Div), the decoder's SwiGLU is
  Sigmoid+Mul, and attention is rank-4 batched MatMul (heads 8, head dim 36, d_model 288). Opset 14. No quantised ops.
- **Zipformer en-20M (fp32):** fixed chunk `x` [N,39,80] (fbank frames), and 35 state inputs (`cached_len_*`, `cached_avg_*`, `cached_key_*`, `cached_val_*`, `cached_conv*`...)
  with dynamic batch `N`. 63 Conv: 40 pointwise k=1, **20 depthwise k=31 (group 256)**, and 3 Conv2d k=3x3 in the subsampling front end; the decoder has 1 depthwise
  Conv1d k=2 (group 128). 5 Softmax use **axis=1**. There are Split, Tile, CumSum, GatherElements and Reciprocal nodes. Most Transposes are rank 3/4 perms. Shape inference left
  many ranks unknown (`?` in `detail.txt`). Opset 13. The int8 variant replaces 122 of the 162 MatMuls with `DynamicQuantizeLinear` (119) + `MatMulInteger` (124) + Cast, and
  the decoder uses one `DequantizeLinear` for the embedding.
- **Whisper tiny.en:** encoder input `input_features` [batch, 80, frames] (log-mel computed outside the graph). 2 Conv1d k=3. Exact-Erf GELU, decomposed
  LayerNorm, rank-3 batched attention MatMul (heads folded into the batch). Decoder dims are dynamic. Opset 14. No quantised ops. 802 `Constant` nodes (folded shape constants).
- **Kokoro-82M (fp32):** inputs `input_ids` [1, sequence_length] INT64, `style` [1,256], `speed` [1]; output is a waveform. Opset 20. No quantised ops.
  It holds the most distinct ops: 6 bidirectional **LSTM** (hidden 256), 88 Conv1d (dilated, d=3/5, k up to 11), 6 **ConvTranspose** (two depthwise, g=512/1090),
  6 **Resize** (nearest and linear), 1 **STFT** plus Atan/Sin/Exp (the iSTFTNet harmonic source and phase), reflect **Pad**, LeakyRelu, 73 Gemm, 31 LayerNormalization (25 with eps 1e-12),
  130 ReduceMean (AdaIN/InstanceNorm decomposed), NonZero/ScatterND/CumSum/Round/Floor (duration-to-alignment expansion, a data-dependent output length), and rank-4 batched attention.
- **[supp] Moonshine streaming tiny (3rd-party):** opset 20 with fused `LayerNormalization` (eps 1e-5) and an ONNX `Gelu` op (approximate='none'). There are 30 IsNaN, and And/Or/Not/Mod/Sign/Asinh
  in the streaming front end. Encoder input `input_values` [batch, audio_len] with an `attention_mask`; decoder d_model 320 with 8 heads of dim 40.

## 4. Comparison: each op_type across all graphs vs our general executor

Cells are node counts summed over the model's graphs, with both If branches counted. "narrower" means our op exists but lacks what the graph needs.

| op_type | Moonshine tiny (non-streaming, fp32) | Zipformer en-20M (fp32) | Whisper tiny.en (fp32) | Kokoro-82M v1.0 (fp32) | [supp] Zipformer en-20M (int8) | [supp] Moonshine streaming tiny (3rd-party ONNX) | our general executor |
|---|---|---|---|---|---|---|---|
| Add | 195 | 302 | 206 | 441 | 294 | 144 | narrower: F32 rank-2 only; graphs need rank 3/4, scalar/rank-1 broadcast, INT64 shape math |
| And |  |  |  | 1 |  | 11 | no |
| Asinh |  |  |  |  |  | 1 | no |
| Atan |  |  |  | 1 |  |  | no |
| Cast | 29 | 61 | 3 | 18 | 144 | 9 | no |
| Clip |  |  |  | 1 |  |  | no |
| Concat | 231 | 229 | 173 | 72 | 199 | 122 | no |
| Constant | 12 | 1405 | 802 |  |  |  | no as an op (structural; an importer would fold it into initializers) |
| ConstantOfShape | 2 | 14 | 2 | 6 |  |  | no |
| Conv | 3 | 64 | 2 | 88 | 64 | 4 | no (only gdn_causal_conv1d_update, a single-token depthwise conv1d+SiLU helper outside OpKind) |
| ConvTranspose |  |  |  | 6 |  |  | no |
| Cos | 3 |  |  | 1 |  | 1 | no |
| CumSum |  | 10 |  | 2 | 10 |  | no |
| DequantizeLinear |  |  |  |  | 1 |  | no |
| Div | 83 | 5 | 49 | 94 | 5 | 4 | no |
| DynamicQuantizeLinear |  |  |  |  | 119 |  | no |
| Equal | 2 | 4 | 1 | 4 | 4 | 1 | no |
| Erf | 8 |  | 14 |  |  |  | no |
| Exp |  |  |  | 1 |  |  | no |
| Expand | 2 | 14 | 1 | 5 | 4 | 10 | no |
| Floor |  |  |  | 1 |  |  | no |
| Gather | 80 | 252 | 52 | 121 | 252 | 3 | narrower: Embedding only: I32 rank-1 index, rank-2 table, axis 0; graphs use INT64 [batch,seq] indices and shape-math Gathers |
| GatherElements |  | 10 |  |  | 10 |  | no |
| GatherND |  |  |  |  |  | 1 | no |
| Gelu |  |  |  |  |  | 6 | narrower: tanh approximation only; graph asks approximate='none' (erf) |
| Gemm |  | 2 |  | 73 |  |  | no (expressible as our rank-2 Transpose+Matmul+Add, transB=1 in every node) |
| Greater | 2 |  |  | 3 |  | 2 | no |
| GreaterOrEqual |  |  |  | 1 |  | 2 | no |
| Identity |  |  |  |  |  | 12 | yes (F32) |
| If | 1 |  | 1 |  |  |  | no (control flow; merged-decoder branch select) |
| InstanceNormalization | 1 |  |  |  |  |  | no |
| IsNaN |  |  |  |  |  | 30 | no |
| LSTM |  |  |  | 6 |  |  | no |
| LayerNormalization |  |  |  | 31 |  | 51 | yes for last axis with eps 1e-5 (Moonshine-streaming 3p); narrower for Kokoro: 25 of 31 nodes use eps 1e-12, ours is fixed 1e-5 |
| LeakyRelu |  |  |  | 28 |  |  | no |
| Less |  |  | 1 | 2 |  | 5 | no |
| LessOrEqual |  |  |  |  |  | 1 | no |
| MatMul | 209 | 162 | 138 | 102 | 40 | 208 | narrower: rank-2 x rank-2 only; graphs need rank-3 x rank-2 and batched rank-3/rank-4 |
| MatMulInteger |  |  |  |  | 124 |  | no |
| Max |  |  |  |  |  | 1 | no |
| Mod |  |  |  |  |  | 1 | no |
| Mul | 226 | 212 | 104 | 315 | 436 | 151 | narrower: F32 rank-2 only; graphs need rank 3/4, scalar/rank-1 broadcast, INT64 shape math |
| Neg | 36 | 20 |  |  | 20 | 25 | no |
| NonZero |  |  |  | 1 |  |  | no |
| Not |  |  |  |  |  | 1 | no |
| Or |  |  |  |  |  | 2 | no |
| Pad |  |  |  | 2 |  | 2 | no |
| Pow | 51 | 10 | 35 | 62 | 10 | 1 | no |
| Range | 5 | 30 | 1 | 2 | 30 | 5 | no |
| Reciprocal |  | 10 |  |  | 10 |  | no |
| ReduceMean | 102 | 10 | 70 | 130 | 10 | 2 | no |
| ReduceSum |  | 10 |  | 1 | 10 | 1 | no |
| Relu |  | 1 |  |  | 1 |  | yes (F32) |
| Reshape | 151 | 124 | 164 | 61 | 124 | 204 | narrower: 1 input, target from declared IO shape only; ONNX takes a runtime INT64 shape tensor (0/-1 dims) |
| Resize |  |  |  | 6 |  |  | no |
| Round |  |  |  | 1 |  |  | no |
| STFT |  |  |  | 1 |  |  | no |
| ScatterND |  |  |  | 1 |  |  | no |
| Shape | 135 | 185 | 53 | 73 | 100 | 30 | no |
| Sigmoid | 12 | 73 |  | 1 | 73 | 14 | no (Silu exists only on the real-LM path, rejected on the general route) |
| Sign |  |  |  |  |  | 1 | no |
| Sin | 3 |  |  | 51 |  | 1 | no |
| Slice | 242 | 99 | 4 | 170 | 99 | 170 | no |
| Softmax | 30 | 15 | 20 | 12 | 15 | 30 | yes (last axis, F32); narrower for Zipformer encoder: 5 nodes use axis=1 |
| Split |  | 20 |  |  | 20 | 12 | no |
| Sqrt | 123 |  | 35 | 90 |  | 1 | no |
| Squeeze |  | 1 | 2 | 5 | 1 | 6 | no |
| Sub | 51 | 93 | 36 | 68 | 83 | 3 | no |
| Tanh | 1 | 1 |  | 13 | 1 |  | no |
| Tile |  | 10 |  |  | 10 |  | no |
| Transpose | 144 | 125 | 95 | 89 | 125 | 141 | narrower: rank-2 swap only; graphs use rank-3/4 perms |
| Trilu | 1 |  |  |  |  |  | no |
| Unsqueeze | 255 | 471 | 249 | 192 | 343 | 63 | no |
| Where | 2 | 4 | 2 | 7 | 4 | 35 | no |

Structural observation: every graph is exported **decomposed**. LayerNorm appears as ReduceMean/Sub/Pow/Add/Sqrt/Div in Moonshine, Whisper, Zipformer and most of Kokoro's norms. GELU appears as
Div/Erf/Add/Mul, SiLU/SwiGLU as Sigmoid+Mul, and RoPE as Sin/Cos/Neg/Slice/Concat. Our fused LayerNorm, Gelu and the real-LM Silu/Rope would therefore only apply after a pattern-fusing
importer. Even then our Gelu is the tanh approximation while Moonshine and Whisper use exact erf GELU. Much of the node count (Shape, Gather, Unsqueeze, Concat, Slice, Cast,
Range, ConstantOfShape, Equal, Where, Expand, Constant) is INT64 shape arithmetic, which constant-folds away if the shapes are fixed at import time. That was not measured here.

## 5. Per model: op types we lack or have only in narrower form

"no" and "narrower" types counted together. The node count is the total nodes of those types, over all of the model's graphs and both If branches.

| model | graphs | total nodes | op types | op types yes | op types narrower | op types no | lacking+narrower types | nodes in those types | same, excluding Constant |
|---|---|---|---|---|---|---|---|---|---|
| Moonshine tiny (non-streaming, fp32) | 2 | 2433 | 34 | 1 (Softmax) | 6 (Add, Gather, MatMul, Mul, Reshape, Transpose) | 27 | 33 | 2403 | 32 types / 2391 nodes |
| Zipformer en-20M (fp32) | 3 | 4058 | 35 | 1 (Relu) | 7 (Add, Gather, MatMul, Mul, Reshape, Softmax, Transpose) | 27 | 34 | 4057 | 33 types / 2652 nodes |
| Whisper tiny.en (fp32) | 2 | 2315 | 28 | 1 (Softmax) | 6 (Add, Gather, MatMul, Mul, Reshape, Transpose) | 21 | 27 | 2295 | 26 types / 1493 nodes |
| Kokoro-82M v1.0 (fp32) | 1 | 2463 | 49 | 1 (Softmax) | 7 (Add, Gather, LayerNormalization, MatMul, Mul, Reshape, Transpose) | 41 | 48 | 2451 | 48 types / 2451 nodes |
| [supp] Zipformer en-20M (int8) | 3 | 2795 | 35 | 1 (Relu) | 7 (Add, Gather, MatMul, Mul, Reshape, Softmax, Transpose) | 27 | 34 | 2794 | 34 types / 2794 nodes |
| [supp] Moonshine streaming tiny (3rd-party ONNX) | 3 | 1531 | 46 | 3 (Identity, LayerNormalization, Softmax) | 7 (Add, Gather, Gelu, MatMul, Mul, Reshape, Transpose) | 36 | 43 | 1438 | 43 types / 1438 nodes |

Headline (primary four models, fp32):
- **Moonshine tiny (non-streaming):** 33 of 34 op types missing or narrower, **2403** of 2433 nodes (only Softmax fully supported). Excluding `Constant`: 32 types, 2391 nodes.
- **Zipformer en-20M:** 34 of 35 types, **4057** of 4058 nodes (only Relu). Excluding `Constant`: 33 types, 2652 nodes.
- **Whisper tiny.en:** 27 of 28 types, **2295** of 2315 nodes (only Softmax). Excluding `Constant`: 26 types, 1493 nodes.
- **Kokoro-82M:** 48 of 49 types, **2451** of 2463 nodes (only Softmax). It has no `Constant` nodes.

Narrower types per model: Moonshine and Whisper 6 (Add, Gather, MatMul, Mul, Reshape, Transpose). Zipformer 7 (those six plus Softmax, which has axis=1 on 5 nodes).
Kokoro 7 (the six plus LayerNormalization, eps 1e-12 on 25 nodes). The remainder are "no".

Lists of the "no" types per model:

- Moonshine tiny (non-streaming, fp32): no = Cast, Concat, Constant, ConstantOfShape, Conv, Cos, Div, Equal, Erf, Expand, Greater, If, InstanceNormalization, Neg, Pow, Range, ReduceMean, Shape, Sigmoid, Sin, Slice, Sqrt, Sub, Tanh, Trilu, Unsqueeze, Where
- Zipformer en-20M (fp32): no = Cast, Concat, Constant, ConstantOfShape, Conv, CumSum, Div, Equal, Expand, GatherElements, Gemm, Neg, Pow, Range, Reciprocal, ReduceMean, ReduceSum, Shape, Sigmoid, Slice, Split, Squeeze, Sub, Tanh, Tile, Unsqueeze, Where
- Whisper tiny.en (fp32): no = Cast, Concat, Constant, ConstantOfShape, Conv, Div, Equal, Erf, Expand, If, Less, Pow, Range, ReduceMean, Shape, Slice, Sqrt, Squeeze, Sub, Unsqueeze, Where
- Kokoro-82M v1.0 (fp32): no = And, Atan, Cast, Clip, Concat, ConstantOfShape, Conv, ConvTranspose, Cos, CumSum, Div, Equal, Exp, Expand, Floor, Gemm, Greater, GreaterOrEqual, LSTM, LeakyRelu, Less, NonZero, Pad, Pow, Range, ReduceMean, ReduceSum, Resize, Round, STFT, ScatterND, Shape, Sigmoid, Sin, Slice, Sqrt, Squeeze, Sub, Tanh, Unsqueeze, Where
- [supp] Zipformer en-20M (int8): no = Cast, Concat, Conv, CumSum, DequantizeLinear, Div, DynamicQuantizeLinear, Equal, Expand, GatherElements, MatMulInteger, Neg, Pow, Range, Reciprocal, ReduceMean, ReduceSum, Shape, Sigmoid, Slice, Split, Squeeze, Sub, Tanh, Tile, Unsqueeze, Where
- [supp] Moonshine streaming tiny (3rd-party ONNX): no = And, Asinh, Cast, Concat, Conv, Cos, Div, Equal, Expand, GatherND, Greater, GreaterOrEqual, IsNaN, Less, LessOrEqual, Max, Mod, Neg, Not, Or, Pad, Pow, Range, ReduceMean, ReduceSum, Shape, Sigmoid, Sign, Sin, Slice, Split, Sqrt, Squeeze, Sub, Unsqueeze, Where

## 6. What could not be checked

- **The official Moonshine streaming tiny** is published only as `.ort` (ORT flatbuffer). It was skipped as instructed, and its real op set is unknown here. The third-party
  ONNX export (supplement) is a proxy only: different exporter (PyTorch 2.11, opset 20) and not verified against the official model.
- **The moonshine-ai/moonshine GitHub repo @ d8d8fa29**: the README at that commit was readable via raw.githubusercontent.com and mentions no model download URLs.
  The GitHub API tree listing was refused ("GitHub access to this repository is not enabled for this session"). Three guessed raw paths for download code returned 404.
  I did not confirm from that repo where its `.ort` models are fetched from.
- **Ranks:** ONNX shape inference left many tensors with unknown rank in the Zipformer encoder and Kokoro (shown as `?` in `detail.txt`). The rank breakdowns there are partial.
  The "narrower" verdicts for Add, Mul, MatMul and Transpose rest on the ranks that were inferred (rank-3/4 operands and perms are present in every model).
- **Constant folding was not run.** How many of the shape-arithmetic nodes disappear at fixed input shapes was not measured.
- **Numerical fit was not tested.** For example, our LayerNorm eps 1e-5 against Kokoro's 1e-12, and our tanh GELU against erf GELU, are noted from the attributes only and were not evaluated.
- Non-fp32 variants (q4, int8, fp16, bnb4) of Moonshine, Whisper and Kokoro were not parsed. The UsefulSensors/moonshine non-streaming ONNX copies were not compared with the onnx-community ones.
- The Zipformer int8 files declare many opset domains (`com.microsoft`, `com.ms.internal.nhwc`, ...), but every node uses the default domain. Only the domain declarations were seen; no contrib op is used.
