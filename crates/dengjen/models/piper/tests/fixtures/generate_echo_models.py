"""Generates the `echo_*`, `bad_*` and streaming ONNX fixtures next to this file.

An echo model returns its own inputs as one float32 vector: `input_lengths`, the ids,
then every other input in declaration order. A speaker embedding contributes its
width and the sum of its absolute values.
"""

import pathlib

import numpy as np
import onnx
from onnx import TensorProto as T
from onnx import helper, numpy_helper

HERE = pathlib.Path(__file__).parent
I64, F32, I32 = T.INT64, T.FLOAT, T.INT32

IDS = ("input", "ids", I64, [1, None])
LEN = ("input_lengths", "len", I64, [1])
SCALES = ("scales", "scales", F32, [3])
CORE = [IDS, LEN, SCALES]
SID = ("sid", "sid", I64, [1])
LID = ("lid", "lid", I64, [1])
PROSODY = ("prosody_features", "prosody", I64, [1, None, 3])
MASK = ("speaker_embedding_mask", "mask", I64, [1, 1])


def emb(width, name="speaker_embedding"):
    return (name, "emb", F32, [1, width])


def renamed(spec, name):
    return (name, *spec[1:])


def const(name, value, dtype):
    return numpy_helper.from_array(np.array(value, dtype=dtype), name=name)


def node(op, inputs, output, **attrs):
    return helper.make_node(op, inputs, [output], **attrs)


def info(name, elem=F32, shape=(None, None, None)):
    return helper.make_tensor_value_info(name, elem, shape)


def make_model(name, nodes, inputs, outputs, inits=()):
    graph = helper.make_graph(nodes, name, inputs, outputs, initializer=list(inits))
    return helper.make_model(graph, ir_version=10, opset_imports=[helper.make_opsetid("", 17)])


def save(name, model):
    onnx.checker.check_model(model)
    (HERE / f"{name}.onnx").write_bytes(model.SerializeToString())


def declared(specs):
    return [info(name, elem, shape) for name, _, elem, shape in specs]


def flatten_nodes(name, kind):
    if kind != "emb":
        return [
            node("Cast", [name], f"{name}_f", to=F32),
            node("Reshape", [f"{name}_f", "flat"], f"{name}_v"),
        ], [f"{name}_v"]
    return [
        node("Shape", [name], f"{name}_shape", start=1),
        node("Cast", [f"{name}_shape"], f"{name}_w", to=F32),
        node("Abs", [name], f"{name}_abs"),
        node("ReduceSum", [f"{name}_abs"], f"{name}_sum", keepdims=0),
        node("Reshape", [f"{name}_sum", "flat"], f"{name}_s"),
    ], [f"{name}_w", f"{name}_s"]


def echo_parts(specs):
    rank = {"len": 0, "ids": 1}
    nodes, parts = [], []
    for name, kind, _, _ in sorted(specs, key=lambda s: rank.get(s[1], 2)):
        more, names = flatten_nodes(name, kind)
        nodes += more
        parts += names
    return nodes, parts


def echo(name, specs):
    nodes, parts = echo_parts(specs)
    nodes.append(node("Concat", parts, "flat_out", axis=0))
    nodes.append(node("Reshape", ["flat_out", "audio_shape"], "output"))
    inits = [const("flat", [-1], np.int64), const("audio_shape", [1, 1, -1], np.int64)]
    save(name, make_model(name, nodes, declared(specs), [info("output")], inits))


def constant_model(name, specs, value):
    nodes = [node("Identity", ["audio"], "output")]
    inits = [const("audio", np.full((1, 1, len(value)), value), np.float32)]
    return make_model(name, nodes, declared(specs), [info("output")], inits)


def rejected(name, specs):
    save(name, constant_model(name, specs, [0.5]))


def build_echo_models():
    echo("echo_basic", CORE)
    echo("echo_reordered", [SCALES, LEN, IDS])
    echo("echo_sid", CORE + [SID])
    echo("echo_lid", CORE + [LID])
    echo("echo_prosody", CORE + [PROSODY])
    echo("echo_full", CORE + [SID, LID, PROSODY, emb(4), MASK])
    echo("echo_embedding_dynamic", CORE + [emb("dim", "speaker_embeddings")])


def build_positional_models():
    x = [renamed(IDS, "x0"), renamed(LEN, "x1"), renamed(SCALES, "x2")]
    x3 = renamed(SID, "x3")
    echo("positional3", x)
    echo("positional4", x + [x3])
    echo("positional_float_lengths", [x[0], ("x1", "len", F32, [1]), x[2]])
    echo("positional_int32_ids", [("x0", "ids", I32, [1, None]), x[1], x[2]])
    echo("positional_misplaced_matching", [x[0], renamed(LEN, "input"), x[2]])
    rejected("bad_positional_misplaced", [renamed(LEN, "input_lengths"), x[1], x[2]])
    rejected("bad_positional_speaker", x + [("x3", "sid", F32, [1])])
    rejected("bad_positional_five", x + [x3, renamed(SID, "x4")])
    rejected("bad_positional_with_lid", x + [LID])


def build_rejected_named_models():
    rejected("bad_no_inputs", [])
    rejected("bad_missing_scales", [IDS, LEN])
    rejected("bad_ids_type", [("input", "ids", I32, [1, None]), LEN, SCALES])
    rejected("bad_ids_rank", [("input", "ids", I64, [None]), LEN, SCALES])
    rejected("bad_lengths_batch", [IDS, ("input_lengths", "len", I64, [2]), SCALES])
    rejected("bad_scales_size", [IDS, LEN, ("scales", "scales", F32, [4])])
    rejected("bad_sid_type", CORE + [("sid", "sid", I32, [1])])
    rejected("bad_prosody_width", CORE + [("prosody_features", "prosody", I64, [1, None, 2])])
    rejected("bad_prosody_type", CORE + [("prosody_features", "prosody", F32, [1, None, 3])])
    rejected("bad_embedding_rank", CORE + [("speaker_embedding", "emb", F32, [256])])
    rejected("bad_embedding_type", CORE + [("speaker_embedding", "emb", I64, [1, 256])])
    rejected("bad_embedding_wide", CORE + [emb(16385)])
    rejected("bad_embedding_twice", CORE + [emb(4), emb(4, "speaker_embeddings")])
    rejected("bad_mask_shape", CORE + [("speaker_embedding_mask", "mask", I64, [1, 2])])


FRAME_NODES = [
    node("Gather", ["scales", "one"], "length_scale"),
    node("Cast", ["length_scale"], "frames", to=I64),
    node("Range", ["zero", "frames", "one"], "range"),
    node("Cast", ["range"], "range_f", to=F32),
    node("Reshape", ["range_f", "audio_shape"], "z"),
    node("Mul", ["z", "nought"], "zeros"),
    node("Add", ["zeros", "unit"], "y_mask"),
]
FRAME_INITS = [
    const("zero", 0, np.int64),
    const("one", 1, np.int64),
    const("audio_shape", [1, 1, -1], np.int64),
    const("nought", 0, np.float32),
    const("unit", 1, np.float32),
]


def encoder(name, outputs, specs=CORE, extra=()):
    infos = [info(output) for output in outputs]
    model = make_model(name, FRAME_NODES + list(extra), declared(specs), infos, FRAME_INITS)
    save(name, model)


def build_encoders():
    encoder("frames_encoder", ["z", "y_mask"])
    g_nodes = [node("Cast", ["sid"], "sid_f", to=F32), node("Reshape", ["sid_f", "audio_shape"], "g")]
    encoder("frames_encoder_g", ["z", "y_mask", "g"], CORE + [SID], g_nodes)
    encoder("encoder_no_z", ["y_mask"])
    encoder("encoder_no_y_mask", ["z"])
    for name, broken, good in [("encoder_z_rank2", "z", "y_mask"), ("encoder_y_mask_rank2", "y_mask", "z")]:
        encoder_rank2(name, broken, good)


def encoder_rank2(name, broken, good):
    rename = {broken: f"{broken}_rank3"}
    nodes = []
    for source in FRAME_NODES:
        copy = onnx.NodeProto()
        copy.CopyFrom(source)
        copy.output[:] = [rename.get(o, o) for o in copy.output]
        copy.input[:] = [rename.get(i, i) for i in copy.input]
        nodes.append(copy)
    nodes.append(node("Reshape", ["range_f", "rank2"], broken))
    inits = FRAME_INITS + [const("rank2", [1, -1], np.int64)]
    outputs = [info(broken, F32, [None, None]), info(good)]
    save(name, make_model(name, nodes, declared(CORE), outputs, inits))


def build_echo_encoder():
    nodes, parts = echo_parts(CORE)
    nodes += [
        node("Concat", parts, "flat_out", axis=0),
        node("Reshape", ["flat_out", "audio_shape"], "z"),
        node("Mul", ["z", "nought"], "zeros"),
        node("Add", ["zeros", "unit"], "y_mask"),
    ]
    inits = [
        const("flat", [-1], np.int64),
        const("audio_shape", [1, 1, -1], np.int64),
        const("nought", 0, np.float32),
        const("unit", 1, np.float32),
    ]
    model = make_model("echo_encoder", nodes, declared(CORE), [info("z"), info("y_mask")], inits)
    save("echo_encoder", model)


def decoder(name, hop, with_g=False, fail_at=None):
    """Sample `k` of frame value `f` is `f * hop + k`, plus `g * 100000` when `g` is taken."""
    nodes = [
        node("Mul", ["z", "y_mask"], "masked"),
        node("Unsqueeze", ["masked", "last"], "tall"),
        node("Mul", ["tall", "hop"], "scaled"),
        node("Add", ["scaled", "steps"], "grid"),
        node("Reshape", ["grid", "audio_shape"], "plain"),
    ]
    inits = [
        const("last", [3], np.int64),
        const("hop", hop, np.float32),
        const("steps", np.arange(hop), np.float32),
        const("audio_shape", [1, 1, -1], np.int64),
    ]
    inputs = [info("z", F32, [1, 1, None]), info("y_mask", F32, [1, 1, None])]
    if with_g:
        inputs.append(info("g", F32, [1, 1, 1]))
        nodes += [node("Mul", ["g", "big"], "offset"), node("Add", ["plain", "offset"], "output")]
        inits.append(const("big", 100000, np.float32))
    elif fail_at is not None:
        nodes += fail_nodes()
        inits += [const("zero", 0, np.int64), const("bad_frame", fail_at, np.float32)]
        inits.append(const("table", [0], np.float32))
    else:
        nodes.append(node("Identity", ["plain"], "output"))
    save(name, make_model(name, nodes, inputs, [info("output")], inits))


def fail_nodes():
    """An out-of-bounds `Gather` when the first frame of the slice is `bad_frame`."""
    return [
        node("Gather", ["z", "zero"], "first", axis=2),
        node("Equal", ["first", "bad_frame"], "is_bad"),
        node("Cast", ["is_bad"], "index", to=I64),
        node("Gather", ["table", "index"], "nothing", axis=0),
        node("Add", ["plain", "nothing"], "output"),
    ]


def build_slow_model():
    """Loops `length_scale` times, then returns the loop count."""
    body = helper.make_graph(
        [node("Identity", ["cond_in"], "cond_out"), node("Add", ["acc_in", "step"], "acc_out")],
        "body",
        [info("i", I64, []), info("cond_in", T.BOOL, []), info("acc_in", F32, [1])],
        [info("cond_out", T.BOOL, []), info("acc_out", F32, [1])],
        initializer=[const("step", [1], np.float32)],
    )
    nodes = [
        node("Gather", ["scales", "one"], "length_scale"),
        node("Cast", ["length_scale"], "trips", to=I64),
        helper.make_node("Loop", ["trips", "", "start"], ["total"], body=body),
        node("Reshape", ["total", "audio_shape"], "output"),
    ]
    inits = [
        const("one", 1, np.int64),
        const("start", [0], np.float32),
        const("audio_shape", [1, 1, -1], np.int64),
    ]
    save("slow_loop", make_model("slow_loop", nodes, declared(CORE), [info("output")], inits))


def build_external_data_model():
    """The weights depend on an input, so ONNX Runtime cannot fold them away while loading."""
    nodes = [
        node("ReduceSum", ["scales"], "sum", keepdims=0),
        node("Mul", ["sum", "weights"], "output"),
    ]
    weights = const("weights", [[[0.125 * n for n in range(8)]]], np.float32)
    model = make_model("external_data", nodes, declared(CORE), [info("output")], [weights])
    onnx.save_model(
        model,
        str(HERE / "external_data.onnx"),
        save_as_external_data=True,
        all_tensors_to_one_file=True,
        location="external_weights.data",
        size_threshold=0,
    )


def main():
    build_echo_models()
    build_positional_models()
    build_rejected_named_models()
    build_encoders()
    build_echo_encoder()
    decoder("frames_decoder_hop1", 1)
    decoder("frames_decoder_hop4", 4)
    decoder("frames_decoder_hop256", 256)
    decoder("frames_decoder_g", 4, with_g=True)
    decoder("frames_decoder_fails_at_25", 4, fail_at=25)
    build_slow_model()
    save("constant_inside", constant_model("constant_inside", CORE, [0.25] * 4))
    save("constant_outside", constant_model("constant_outside", CORE, [0.75] * 4))
    (HERE / "external_weights.data").unlink(missing_ok=True)
    build_external_data_model()


main()
