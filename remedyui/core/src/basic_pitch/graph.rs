//! A small interpreter for the Basic Pitch TensorFlow.js graph (`model.json` + weights):
//! the ops that graph uses, with the TensorFlow.js CPU kernels' arithmetic (math in `f64`,
//! stored as `f32`; convolutions accumulate in the same order), so the activations match the
//! web app's. Anything the graph needs that is not supported fails at load, not mid-song.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::Value;

type R<T> = Result<T, String>;

/// One window's model outputs, `[172 × 88]`, `[172 × 88]` and `[172 × 264]`.
pub(crate) struct Outputs {
    pub frames: Vec<f32>,
    pub onsets: Vec<f32>,
    pub contours: Vec<f32>,
}

#[derive(Clone, Debug)]
enum Data {
    F(Vec<f32>),
    I(Vec<i32>),
}

#[derive(Clone, Debug)]
struct Tensor {
    shape: Vec<usize>,
    data: Data,
}

impl Tensor {
    fn floats(&self) -> R<&[f32]> {
        match &self.data {
            Data::F(v) => Ok(v),
            Data::I(_) => Err("expected a float tensor".into()),
        }
    }

    fn ints(&self) -> R<Vec<i64>> {
        match &self.data {
            Data::I(v) => Ok(v.iter().map(|&x| x as i64).collect()),
            Data::F(_) => Err("expected an int tensor".into()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Red {
    Sum,
    Min,
    Max,
}

#[derive(Debug, Clone, Copy)]
enum Un {
    Neg,
    Sqrt,
    Square,
    Log,
    Sigmoid,
}

#[derive(Debug, Clone, Copy)]
enum Bin {
    Mul,
    Add,
    Sub,
    DivNoNan,
}

#[derive(Debug)]
enum Op {
    Input,
    Const(Tensor),
    Identity,
    Shape,
    StridedSlice { begin: i64, end: i64, new_axis: i64, shrink: i64 },
    Pack(i64),
    Reshape,
    Pad,
    MirrorPad,
    Transpose,
    ExpandDims,
    Squeeze(Vec<i64>),
    Concat,
    Reduce(Red, bool),
    Unary(Un),
    Binary(Bin),
    Conv { stride_h: usize, stride_w: usize, same: bool, relu: bool },
}

struct Node {
    op: Op,
    inputs: Vec<usize>,
}

pub(crate) struct Graph {
    nodes: Vec<Node>,
    order: Vec<usize>,
    uses: Vec<usize>,
    /// frames, onsets, contours.
    outputs: [usize; 3],
}

// Attribute strings are base64 in model.json.
const SAME: &str = "U0FNRQ==";
const VALID: &str = "VkFMSUQ=";
const NHWC: &str = "TkhXQw==";
const REFLECT: &str = "UkVGTEVDVA==";
const BIAS_ADD: &str = "Qmlhc0FkZA==";
const RELU: &str = "UmVsdQ==";

fn as_int(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn attr_int(attr: &Value, name: &str) -> i64 {
    attr.get(name).and_then(|a| a.get("i")).and_then(as_int).unwrap_or(0)
}

fn attr_ints(attr: &Value, name: &str) -> Vec<i64> {
    attr.pointer(&format!("/{name}/list/i"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(as_int).collect())
        .unwrap_or_default()
}

fn attr_str<'a>(attr: &'a Value, name: &str) -> Option<&'a str> {
    attr.get(name).and_then(|a| a.get("s")).and_then(Value::as_str)
}

fn numel(shape: &[usize]) -> usize {
    shape.iter().product()
}

fn strides(shape: &[usize]) -> Vec<usize> {
    let mut s = vec![1; shape.len()];
    for d in (0..shape.len().saturating_sub(1)).rev() {
        s[d] = s[d + 1] * shape[d + 1];
    }
    s
}

/// Build an output by mapping each output index to a source offset (`None` = zero).
fn gather_vec<T: Copy + Default>(
    src: &[T],
    out_shape: &[usize],
    index: &mut dyn FnMut(&[usize]) -> Option<usize>,
) -> Vec<T> {
    let total = numel(out_shape);
    let mut out = Vec::with_capacity(total);
    let mut idx = vec![0usize; out_shape.len()];
    for _ in 0..total {
        out.push(index(&idx).and_then(|o| src.get(o).copied()).unwrap_or_default());
        for d in (0..idx.len()).rev() {
            idx[d] += 1;
            if idx[d] < out_shape[d] {
                break;
            }
            idx[d] = 0;
        }
    }
    out
}

fn gather(t: &Tensor, out_shape: Vec<usize>, mut index: impl FnMut(&[usize]) -> Option<usize>) -> Tensor {
    let data = match &t.data {
        Data::F(v) => Data::F(gather_vec(v, &out_shape, &mut index)),
        Data::I(v) => Data::I(gather_vec(v, &out_shape, &mut index)),
    };
    Tensor { shape: out_shape, data }
}

fn axis(a: i64, rank: usize) -> R<usize> {
    let r = rank as i64;
    let x = if a < 0 { a + r } else { a };
    if (0..r).contains(&x) { Ok(x as usize) } else { Err(format!("axis {a} out of range for rank {rank}")) }
}

impl Graph {
    pub(crate) fn load(json: &Value, weights: &[u8]) -> R<Graph> {
        let mut consts: HashMap<String, Tensor> = HashMap::new();
        let mut offset = 0usize;
        let groups = json
            .get("weightsManifest")
            .and_then(Value::as_array)
            .ok_or("model.json has no weightsManifest")?;
        for group in groups {
            for w in group.get("weights").and_then(Value::as_array).ok_or("weight group without weights")? {
                let name = w.get("name").and_then(Value::as_str).ok_or("weight without a name")?;
                if w.get("quantization").is_some_and(|q| !q.is_null()) {
                    return Err(format!("quantized weight {name} is not supported"));
                }
                let shape: Vec<usize> = w
                    .get("shape")
                    .and_then(Value::as_array)
                    .ok_or("weight without a shape")?
                    .iter()
                    .map(|d| as_int(d).filter(|&d| d >= 0).map(|d| d as usize).ok_or("bad weight shape"))
                    .collect::<Result<_, _>>()?;
                let n = shape.iter().try_fold(1usize, |a, &d| a.checked_mul(d)).ok_or("weight too large")?;
                let bytes = weights.get(
                    offset..n.checked_mul(4).and_then(|b| b.checked_add(offset)).ok_or("weight too large")?,
                );
                let bytes = bytes.ok_or("weights file is too short")?;
                let words = bytes.as_chunks::<4>().0.iter().copied();
                let data = match w.get("dtype").and_then(Value::as_str) {
                    Some("float32") => Data::F(words.map(f32::from_le_bytes).collect()),
                    Some("int32") => Data::I(words.map(i32::from_le_bytes).collect()),
                    other => return Err(format!("weight dtype {other:?} is not supported")),
                };
                offset += n * 4;
                consts.insert(name.to_string(), Tensor { shape, data });
            }
        }
        let list =
            json.pointer("/modelTopology/node").and_then(Value::as_array).ok_or("model.json has no graph")?;
        let mut index: HashMap<&str, usize> = HashMap::new();
        for (i, n) in list.iter().enumerate() {
            index.insert(n.get("name").and_then(Value::as_str).ok_or("node without a name")?, i);
        }
        let mut nodes = Vec::with_capacity(list.len());
        for n in list {
            let name = n.get("name").and_then(Value::as_str).unwrap_or("");
            let op_name = n.get("op").and_then(Value::as_str).ok_or("node without an op")?;
            let attr = n.get("attr").cloned().unwrap_or(Value::Null);
            let mut inputs = Vec::new();
            for i in n.get("input").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
                let s = i.as_str().ok_or("bad node input")?;
                if s.starts_with('^') {
                    continue; // control dependency
                }
                let s = s.strip_suffix(":0").unwrap_or(s);
                inputs.push(*index.get(s).ok_or_else(|| format!("unknown input {s}"))?);
            }
            let need = |k: usize| {
                if inputs.len() == k { Ok(()) } else { Err(format!("{name}: expected {k} inputs")) }
            };
            let op = match op_name {
                "Placeholder" => Op::Input,
                "Const" => Op::Const(consts.remove(name).ok_or_else(|| format!("no weights for {name}"))?),
                "Identity" => Op::Identity,
                "Shape" => Op::Shape,
                "StridedSlice" => {
                    if attr_int(&attr, "ellipsis_mask") != 0 {
                        return Err(format!("{name}: ellipsis masks are not supported"));
                    }
                    need(4)?;
                    Op::StridedSlice {
                        begin: attr_int(&attr, "begin_mask"),
                        end: attr_int(&attr, "end_mask"),
                        new_axis: attr_int(&attr, "new_axis_mask"),
                        shrink: attr_int(&attr, "shrink_axis_mask"),
                    }
                }
                "Pack" => Op::Pack(attr_int(&attr, "axis")),
                "Reshape" => Op::Reshape,
                "Pad" => Op::Pad,
                "MirrorPad" => {
                    if attr_str(&attr, "mode") != Some(REFLECT) {
                        return Err(format!("{name}: only REFLECT mirror padding is supported"));
                    }
                    Op::MirrorPad
                }
                "Transpose" => Op::Transpose,
                "ExpandDims" => Op::ExpandDims,
                "Squeeze" => Op::Squeeze(attr_ints(&attr, "squeeze_dims")),
                "ConcatV2" => Op::Concat,
                "Sum" | "Min" | "Max" => {
                    let keep = attr.pointer("/keep_dims/b").and_then(Value::as_bool).unwrap_or(false);
                    let r = match op_name {
                        "Sum" => Red::Sum,
                        "Min" => Red::Min,
                        _ => Red::Max,
                    };
                    Op::Reduce(r, keep)
                }
                "Neg" => Op::Unary(Un::Neg),
                "Sqrt" => Op::Unary(Un::Sqrt),
                "Square" => Op::Unary(Un::Square),
                "Log" => Op::Unary(Un::Log),
                "Sigmoid" => Op::Unary(Un::Sigmoid),
                "Mul" => Op::Binary(Bin::Mul),
                "Add" | "AddV2" => Op::Binary(Bin::Add),
                "Sub" => Op::Binary(Bin::Sub),
                "DivNoNan" => Op::Binary(Bin::DivNoNan),
                "Conv2D" | "_FusedConv2D" => {
                    if attr_str(&attr, "data_format").is_some_and(|f| f != NHWC) {
                        return Err(format!("{name}: only NHWC convolutions are supported"));
                    }
                    if attr_ints(&attr, "dilations").iter().any(|&d| d != 1)
                        || !attr_ints(&attr, "explicit_paddings").is_empty()
                    {
                        return Err(format!(
                            "{name}: dilated / explicitly padded convolutions are not supported"
                        ));
                    }
                    let st = attr_ints(&attr, "strides");
                    if st.len() != 4 || st[0] != 1 || st[3] != 1 || st[1] < 1 || st[2] < 1 {
                        return Err(format!("{name}: unsupported strides"));
                    }
                    let same = match attr_str(&attr, "padding") {
                        Some(SAME) => true,
                        Some(VALID) => false,
                        _ => return Err(format!("{name}: unsupported padding")),
                    };
                    let mut relu = false;
                    if op_name == "_FusedConv2D" {
                        let fused: Vec<&str> = attr
                            .pointer("/fused_ops/list/s")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Value::as_str).collect())
                            .unwrap_or_default();
                        relu = match fused.as_slice() {
                            [BIAS_ADD] => false,
                            [BIAS_ADD, RELU] => true,
                            _ => return Err(format!("{name}: unsupported fused ops")),
                        };
                        need(3)?;
                    } else {
                        need(2)?;
                    }
                    Op::Conv { stride_h: st[1] as usize, stride_w: st[2] as usize, same, relu }
                }
                other => return Err(format!("{name}: op {other} is not supported")),
            };
            nodes.push(Node { op, inputs });
        }
        let find = |n: &str| index.get(n).copied().ok_or_else(|| format!("model has no {n}"));
        let outputs = [find("Identity_1")?, find("Identity_2")?, find("Identity")?];
        if !matches!(nodes[find("input_2")?].op, Op::Input) {
            return Err("input_2 is not the input".into());
        }
        // Topological order of everything the outputs need.
        let mut order = Vec::new();
        let mut state = vec![0u8; nodes.len()]; // 0 new, 1 open, 2 done
        for &out in &outputs {
            let mut stack = vec![(out, 0usize)];
            while let Some((n, k)) = stack.pop() {
                if k == 0 {
                    if state[n] == 2 {
                        continue;
                    }
                    if state[n] == 1 {
                        return Err("model graph has a cycle".into());
                    }
                    state[n] = 1;
                }
                if let Some(&next) = nodes[n].inputs.get(k) {
                    stack.push((n, k + 1));
                    if state[next] == 1 {
                        return Err("model graph has a cycle".into());
                    }
                    if state[next] == 0 {
                        stack.push((next, 0));
                    }
                } else {
                    state[n] = 2;
                    order.push(n);
                }
            }
        }
        let mut uses = vec![0usize; nodes.len()];
        for &n in &order {
            for &i in &nodes[n].inputs {
                uses[i] += 1;
            }
        }
        Ok(Graph { nodes, order, uses, outputs })
    }

    /// Run one `[1, 43844, 1]` window.
    pub(crate) fn run(&self, audio: Vec<f32>) -> R<Outputs> {
        let mut input = Some(Tensor { shape: vec![1, audio.len(), 1], data: Data::F(audio) });
        let mut vals: Vec<Option<Cow<'_, Tensor>>> = (0..self.nodes.len()).map(|_| None).collect();
        let mut left = self.uses.clone();
        for &i in &self.order {
            let node = &self.nodes[i];
            let out = match &node.op {
                Op::Input => Cow::Owned(input.take().ok_or("input used twice")?),
                Op::Const(t) => Cow::Borrowed(t),
                op => {
                    let args: Vec<&Tensor> = node
                        .inputs
                        .iter()
                        .map(|&j| vals[j].as_deref().ok_or("graph order"))
                        .collect::<Result<_, _>>()?;
                    Cow::Owned(eval(op, &args)?)
                }
            };
            vals[i] = Some(out);
            for &j in &node.inputs {
                left[j] -= 1;
                if left[j] == 0 && !self.outputs.contains(&j) {
                    vals[j] = None;
                }
            }
        }
        let mut take = |k: usize, width: usize| -> R<Vec<f32>> {
            let t = vals[self.outputs[k]].take().ok_or("missing output")?.into_owned();
            if t.shape.last() != Some(&width) {
                return Err("unexpected output shape".into());
            }
            match t.data {
                Data::F(v) => Ok(v),
                Data::I(_) => Err("integer output".into()),
            }
        };
        Ok(Outputs { frames: take(0, 88)?, onsets: take(1, 88)?, contours: take(2, 264)? })
    }
}

fn eval(op: &Op, a: &[&Tensor]) -> R<Tensor> {
    let arg = |k: usize| a.get(k).copied().ok_or_else(|| "missing input".to_string());
    match op {
        Op::Input | Op::Const(_) => Err("not computed".into()),
        Op::Identity => Ok(arg(0)?.clone()),
        Op::Shape => {
            let s = &arg(0)?.shape;
            Ok(Tensor { shape: vec![s.len()], data: Data::I(s.iter().map(|&d| d as i32).collect()) })
        }
        Op::Reshape => {
            let x = arg(0)?;
            let want = arg(1)?.ints()?;
            let total = numel(&x.shape);
            let known: i64 = want.iter().filter(|&&d| d >= 0).product();
            let shape = want
                .iter()
                .map(|&d| match d {
                    -1 if known > 0 => Ok(total / known as usize),
                    d if d >= 0 => Ok(d as usize),
                    _ => Err("bad reshape".to_string()),
                })
                .collect::<R<Vec<usize>>>()?;
            if numel(&shape) != total {
                return Err("reshape size mismatch".into());
            }
            Ok(Tensor { shape, data: x.data.clone() })
        }
        Op::ExpandDims => {
            let x = arg(0)?;
            let d = *arg(1)?.ints()?.first().ok_or("ExpandDims without a dim")?;
            let rank = x.shape.len() as i64;
            let at = if d < 0 { d + rank + 1 } else { d };
            if !(0..=rank).contains(&at) {
                return Err("ExpandDims axis out of range".into());
            }
            let mut shape = x.shape.clone();
            shape.insert(at as usize, 1);
            Ok(Tensor { shape, data: x.data.clone() })
        }
        Op::Squeeze(dims) => {
            let x = arg(0)?;
            let mut drop: Vec<usize> = dims.iter().map(|&d| axis(d, x.shape.len())).collect::<R<_>>()?;
            drop.sort_unstable();
            drop.dedup();
            let mut shape = x.shape.clone();
            for &d in drop.iter().rev() {
                if shape[d] != 1 {
                    return Err("Squeeze of a dimension that is not 1".into());
                }
                shape.remove(d);
            }
            Ok(Tensor { shape, data: x.data.clone() })
        }
        Op::Transpose => {
            let x = arg(0)?;
            let perm: Vec<usize> =
                arg(1)?.ints()?.iter().map(|&p| axis(p, x.shape.len())).collect::<R<_>>()?;
            if perm.len() != x.shape.len() {
                return Err("bad transpose".into());
            }
            let st = strides(&x.shape);
            let shape: Vec<usize> = perm.iter().map(|&p| x.shape[p]).collect();
            Ok(gather(x, shape, |idx| Some(idx.iter().zip(&perm).map(|(&i, &p)| i * st[p]).sum())))
        }
        Op::StridedSlice { begin, end, new_axis, shrink } => {
            strided_slice(arg(0)?, arg(1)?, arg(2)?, arg(3)?, *begin, *end, *new_axis, *shrink)
        }
        Op::Pack(ax) => {
            let first = arg(0)?;
            let rank = first.shape.len();
            let at = axis(*ax, rank + 1)?;
            if a.iter().any(|t| t.shape != first.shape) {
                return Err("Pack of different shapes".into());
            }
            let inner = numel(&first.shape[at..]);
            let outer = numel(&first.shape[..at]);
            let mut shape = first.shape.clone();
            shape.insert(at, a.len());
            let data = match &first.data {
                Data::F(_) => {
                    let parts: Vec<&[f32]> = a.iter().map(|t| t.floats()).collect::<R<_>>()?;
                    Data::F(interleave(&parts, outer, &vec![inner; parts.len()]))
                }
                Data::I(_) => {
                    let parts: Vec<Vec<i32>> = a
                        .iter()
                        .map(|t| t.ints().map(|v| v.iter().map(|&x| x as i32).collect()))
                        .collect::<R<_>>()?;
                    let refs: Vec<&[i32]> = parts.iter().map(Vec::as_slice).collect();
                    Data::I(interleave(&refs, outer, &vec![inner; refs.len()]))
                }
            };
            Ok(Tensor { shape, data })
        }
        Op::Concat => {
            let (axis_t, parts) = a.split_last().ok_or("Concat without inputs")?;
            let first = parts.first().ok_or("Concat without inputs")?;
            let rank = first.shape.len();
            let at = axis(*axis_t.ints()?.first().ok_or("Concat without an axis")?, rank)?;
            let mut shape = first.shape.clone();
            shape[at] = 0;
            for p in parts {
                if p.shape.len() != rank || (0..rank).any(|d| d != at && p.shape[d] != first.shape[d]) {
                    return Err("Concat of different shapes".into());
                }
                shape[at] += p.shape[at];
            }
            let outer = numel(&first.shape[..at]);
            let blocks: Vec<usize> = parts.iter().map(|p| numel(&p.shape[at..])).collect();
            let vals: Vec<&[f32]> = parts.iter().map(|t| t.floats()).collect::<R<_>>()?;
            Ok(Tensor { shape, data: Data::F(interleave(&vals, outer, &blocks)) })
        }
        Op::Pad | Op::MirrorPad => {
            let x = arg(0)?;
            let pads = arg(1)?.ints()?;
            let rank = x.shape.len();
            if pads.len() != rank * 2 || pads.iter().any(|&p| p < 0) {
                return Err("bad paddings".into());
            }
            let mirror = matches!(op, Op::MirrorPad);
            if mirror && (0..rank).any(|d| pads[2 * d].max(pads[2 * d + 1]) as usize >= x.shape[d].max(1)) {
                return Err("mirror padding larger than the input".into());
            }
            let st = strides(&x.shape);
            let shape: Vec<usize> =
                (0..rank).map(|d| x.shape[d] + pads[2 * d] as usize + pads[2 * d + 1] as usize).collect();
            let dims = x.shape.clone();
            Ok(gather(x, shape, |idx| {
                let mut off = 0;
                for d in 0..rank {
                    let dim = dims[d] as i64;
                    let mut i = idx[d] as i64 - pads[2 * d];
                    if mirror {
                        if i < 0 {
                            i = -i;
                        }
                        if i >= dim {
                            i = 2 * (dim - 1) - i;
                        }
                    }
                    if i < 0 || i >= dim {
                        return None;
                    }
                    off += i as usize * st[d];
                }
                Some(off)
            }))
        }
        Op::Reduce(red, keep) => {
            let x = arg(0)?;
            let v = x.floats()?;
            let rank = x.shape.len();
            let axes: Vec<usize> = arg(1)?.ints()?.iter().map(|&d| axis(d, rank)).collect::<R<_>>()?;
            let reduced: Vec<bool> = (0..rank).map(|d| axes.contains(&d)).collect();
            let kept: Vec<usize> = (0..rank).map(|d| if reduced[d] { 1 } else { x.shape[d] }).collect();
            let kst = strides(&kept);
            let n_out = numel(&kept);
            let mut acc = vec![0f64; n_out];
            let mut seen = vec![false; n_out];
            let mut idx = vec![0usize; rank];
            for &val in v {
                let o: usize = (0..rank).filter(|&d| !reduced[d]).map(|d| idx[d] * kst[d]).sum();
                let val = val as f64;
                acc[o] = match red {
                    Red::Sum => acc[o] + val,
                    Red::Min if seen[o] => crate::audio_to_midi::js::min(acc[o], val),
                    Red::Max if seen[o] => crate::audio_to_midi::js::max(acc[o], val),
                    _ => val,
                };
                seen[o] = true;
                for d in (0..rank).rev() {
                    idx[d] += 1;
                    if idx[d] < x.shape[d] {
                        break;
                    }
                    idx[d] = 0;
                }
            }
            let shape =
                if *keep { kept } else { (0..rank).filter(|&d| !reduced[d]).map(|d| x.shape[d]).collect() };
            Ok(Tensor { shape, data: Data::F(acc.into_iter().map(|s| s as f32).collect()) })
        }
        Op::Unary(u) => {
            let x = arg(0)?;
            let v = x.floats()?;
            let out = v
                .iter()
                .map(|&x| {
                    let x = x as f64;
                    (match u {
                        Un::Neg => -x,
                        Un::Sqrt => x.sqrt(),
                        Un::Square => x * x,
                        Un::Log => x.ln(),
                        Un::Sigmoid => 1.0 / (1.0 + (-x).exp()),
                    }) as f32
                })
                .collect();
            Ok(Tensor { shape: x.shape.clone(), data: Data::F(out) })
        }
        Op::Binary(b) => binary(*b, arg(0)?, arg(1)?),
        Op::Conv { stride_h, stride_w, same, relu } => {
            conv(arg(0)?, arg(1)?, a.get(2).copied(), *stride_h, *stride_w, *same, *relu)
        }
    }
}

/// For each outer index, append each part's next block in turn (Pack / Concat).
fn interleave<T: Copy>(parts: &[&[T]], outer: usize, blocks: &[usize]) -> Vec<T> {
    let mut out = Vec::with_capacity(blocks.iter().sum::<usize>() * outer);
    for o in 0..outer {
        for (p, &b) in parts.iter().zip(blocks) {
            out.extend_from_slice(p.get(o * b..(o + 1) * b).unwrap_or(&[]));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn strided_slice(
    x: &Tensor,
    b: &Tensor,
    e: &Tensor,
    s: &Tensor,
    begin_mask: i64,
    end_mask: i64,
    new_axis: i64,
    shrink: i64,
) -> R<Tensor> {
    let (begin, end, step) = (b.ints()?, e.ints()?, s.ints()?);
    if begin.len() != end.len() || begin.len() != step.len() {
        return Err("bad strided slice".into());
    }
    let rank = x.shape.len();
    let mut out_shape = Vec::new();
    // Per input dimension: first index, step, and the output dimension it walks (None = fixed).
    let mut map: Vec<(i64, i64, Option<usize>)> = Vec::new();
    let mut d = 0;
    for i in 0..begin.len() {
        let bit = 1i64 << i;
        if new_axis & bit != 0 {
            out_shape.push(1);
            continue;
        }
        let dim = *x.shape.get(d).ok_or("strided slice past the rank")? as i64;
        let st = step[i];
        if st == 0 {
            return Err("strided slice with step 0".into());
        }
        let norm = |v: i64| if v < 0 { v + dim } else { v };
        if shrink & bit != 0 {
            let at = norm(begin[i]);
            if !(0..dim).contains(&at) {
                return Err("strided slice index out of range".into());
            }
            map.push((at, 0, None));
        } else {
            let (lo, hi) = if st > 0 {
                (
                    if begin_mask & bit != 0 { 0 } else { norm(begin[i]).clamp(0, dim) },
                    if end_mask & bit != 0 { dim } else { norm(end[i]).clamp(0, dim) },
                )
            } else {
                (
                    if begin_mask & bit != 0 { dim - 1 } else { norm(begin[i]).clamp(-1, dim - 1) },
                    if end_mask & bit != 0 { -1 } else { norm(end[i]).clamp(-1, dim - 1) },
                )
            };
            let count = if st > 0 {
                if hi > lo { (hi - lo + st - 1) / st } else { 0 }
            } else if lo > hi {
                (lo - hi - st - 1) / -st
            } else {
                0
            };
            map.push((lo, st, Some(out_shape.len())));
            out_shape.push(count as usize);
        }
        d += 1;
    }
    for &dim in &x.shape[d.min(rank)..] {
        map.push((0, 1, Some(out_shape.len())));
        out_shape.push(dim);
    }
    let st = strides(&x.shape);
    Ok(gather(x, out_shape, |idx| {
        let mut off = 0i64;
        for (k, &(lo, step, od)) in map.iter().enumerate() {
            let i = lo + step * od.map_or(0, |o| idx[o] as i64);
            off += i * st[k] as i64;
        }
        usize::try_from(off).ok()
    }))
}

fn binary(op: Bin, a: &Tensor, b: &Tensor) -> R<Tensor> {
    let (av, bv) = (a.floats()?, b.floats()?);
    let rank = a.shape.len().max(b.shape.len());
    let pad = |s: &[usize]| -> Vec<usize> {
        let mut v = vec![1; rank - s.len()];
        v.extend_from_slice(s);
        v
    };
    let (sa, sb) = (pad(&a.shape), pad(&b.shape));
    let mut shape = Vec::with_capacity(rank);
    for d in 0..rank {
        shape.push(match (sa[d], sb[d]) {
            (x, y) if x == y => x,
            (1, y) => y,
            (x, 1) => x,
            _ => return Err("shapes do not broadcast".into()),
        });
    }
    let (ta, tb) = (strides(&sa), strides(&sb));
    let mut out = Vec::with_capacity(numel(&shape));
    let mut idx = vec![0usize; rank];
    for _ in 0..numel(&shape) {
        let (mut oa, mut ob) = (0, 0);
        for d in 0..rank {
            if sa[d] != 1 {
                oa += idx[d] * ta[d];
            }
            if sb[d] != 1 {
                ob += idx[d] * tb[d];
            }
        }
        let (x, y) = (av[oa] as f64, bv[ob] as f64);
        out.push(
            (match op {
                Bin::Mul => x * y,
                Bin::Add => x + y,
                Bin::Sub => x - y,
                Bin::DivNoNan => {
                    if y == 0.0 {
                        0.0
                    } else {
                        x / y
                    }
                }
            }) as f32,
        );
        for d in (0..rank).rev() {
            idx[d] += 1;
            if idx[d] < shape[d] {
                break;
            }
            idx[d] = 0;
        }
    }
    Ok(Tensor { shape, data: Data::F(out) })
}

/// NHWC × HWIO convolution (+ bias, + ReLU), accumulating like TensorFlow.js's CPU kernel:
/// for each output, over filter rows, columns, then input channels, `y = f32(y + x·w)`.
fn conv(
    x: &Tensor,
    w: &Tensor,
    bias: Option<&Tensor>,
    sh: usize,
    sw: usize,
    same: bool,
    relu: bool,
) -> R<Tensor> {
    let (xv, wv) = (x.floats()?, w.floats()?);
    let [n, h, wd, ci] = <[usize; 4]>::try_from(x.shape.as_slice()).map_err(|_| "conv input must be 4-D")?;
    let [kh, kw, wci, co] =
        <[usize; 4]>::try_from(w.shape.as_slice()).map_err(|_| "conv filter must be 4-D")?;
    if wci != ci {
        return Err("conv channel mismatch".into());
    }
    let bv = match bias {
        Some(b) => {
            let v = b.floats()?;
            if v.len() != co {
                return Err("conv bias size mismatch".into());
            }
            Some(v)
        }
        None => None,
    };
    let (oh, ow, top, left) = if same {
        let oh = h.div_ceil(sh);
        let ow = wd.div_ceil(sw);
        let ph = ((oh.max(1) - 1) * sh + kh).saturating_sub(h);
        let pw = ((ow.max(1) - 1) * sw + kw).saturating_sub(wd);
        (oh, ow, ph / 2, pw / 2)
    } else {
        let oh = if h >= kh { (h - kh) / sh + 1 } else { 0 };
        let ow = if wd >= kw { (wd - kw) / sw + 1 } else { 0 };
        (oh, ow, 0, 0)
    };
    let mut out = vec![0f32; n * oh * ow * co];
    let mut acc = vec![0f32; co];
    for b in 0..n {
        for oy in 0..oh {
            for ox in 0..ow {
                acc.fill(0.0);
                for ky in 0..kh {
                    let iy = (oy * sh + ky) as isize - top as isize;
                    if iy < 0 || iy >= h as isize {
                        continue;
                    }
                    for kx in 0..kw {
                        let ix = (ox * sw + kx) as isize - left as isize;
                        if ix < 0 || ix >= wd as isize {
                            continue;
                        }
                        let xo = ((b * h + iy as usize) * wd + ix as usize) * ci;
                        let wo = (ky * kw + kx) * ci * co;
                        let xs = &xv[xo..xo + ci];
                        let ws = &wv[wo..wo + ci * co];
                        for (c, &xval) in xs.iter().enumerate() {
                            let xval = xval as f64;
                            for (y, &wt) in acc.iter_mut().zip(&ws[c * co..(c + 1) * co]) {
                                *y = (*y as f64 + xval * wt as f64) as f32;
                            }
                        }
                    }
                }
                let o = ((b * oh + oy) * ow + ox) * co;
                for (k, &y) in acc.iter().enumerate() {
                    let mut v = y;
                    if let Some(bv) = bv {
                        v = (v as f64 + bv[k] as f64) as f32;
                    }
                    if relu && v < 0.0 {
                        v = 0.0;
                    }
                    out[o + k] = v;
                }
            }
        }
    }
    Ok(Tensor { shape: vec![n, oh, ow, co], data: Data::F(out) })
}
