"""Generates the MeloTTS echo networks next to this file.

`echo` returns its inputs as one float32 vector `y`: the phone ids, the length, the tone ids, the
speaker id, then noise_scale, length_scale and noise_scale_w.
"""

import pathlib

import numpy as np
import onnx
from onnx import TensorProto as T
from onnx import helper, numpy_helper

HERE = pathlib.Path(__file__).parent

INPUTS = {
    "x": (T.INT64, (1, None)),
    "x_lengths": (T.INT64, (1,)),
    "tones": (T.INT64, (1, None)),
    "sid": (T.INT64, (1,)),
    "noise_scale": (T.FLOAT, (1,)),
    "length_scale": (T.FLOAT, (1,)),
    "noise_scale_w": (T.FLOAT, (1,)),
}


def node(op, inputs, output, **attrs):
    return helper.make_node(op, inputs, [output], **attrs)


def declare(name, elem=T.FLOAT, shape=(None,)):
    return helper.make_tensor_value_info(name, elem, list(shape))


def flat():
    return numpy_helper.from_array(np.array([-1], dtype=np.int64), name="flat")


def floats(name, values):
    return numpy_helper.from_array(np.array(values, dtype=np.float32), name=name)


def echo_nodes(output):
    nodes, parts = [], []
    for name in INPUTS:
        nodes.append(node("Cast", [name], f"{name}_f", to=T.FLOAT))
        nodes.append(node("Reshape", [f"{name}_f", "flat"], f"{name}_v"))
        parts.append(f"{name}_v")
    return nodes + [node("Concat", parts, output, axis=0)]


def write(name, nodes, outputs, initializers=(), order=tuple(INPUTS), external=None):
    inputs = [declare(n, *INPUTS[n]) for n in order]
    graph = helper.make_graph(nodes, name, inputs, outputs, initializer=list(initializers))
    model = helper.make_model(graph, ir_version=10, opset_imports=[helper.make_opsetid("", 17)])
    onnx.checker.check_model(model)
    if external is None:
        (HERE / f"{name}.onnx").write_bytes(model.SerializeToString())
        return
    (HERE / external).unlink(missing_ok=True)
    onnx.save_model(
        model,
        str(HERE / f"{name}.onnx"),
        save_as_external_data=True,
        all_tensors_to_one_file=True,
        location=external,
        size_threshold=0,
    )


def save_echoes():
    write("echo", echo_nodes("y"), [declare("y")], [flat()])
    reordered = tuple(reversed(INPUTS))
    write("echo_reordered", echo_nodes("y"), [declare("y")], [flat()], order=reordered)
    extra = [node("Identity", ["other_value"], "other")] + echo_nodes("y")
    inits = [flat(), floats("other_value", [0.25] * 4)]
    write("extra_output", extra, [declare("other"), declare("y")], inits)
    write("no_y", echo_nodes("audio"), [declare("audio")], [flat()])
    write("int_y", [node("Identity", ["x"], "y")], [declare("y", T.INT64, (1, None))])


def save_variants():
    """`fails_on_high_ids` fails while running when a phone id is 10 or more."""
    nodes = [
        node("Gather", ["table", "x"], "looked_up"),
        node("Cast", ["x"], "x_f", to=T.FLOAT),
        node("Add", ["x_f", "looked_up"], "sum"),
        node("Reshape", ["sum", "flat"], "y"),
    ]
    write("fails_on_high_ids", nodes, [declare("y")], [floats("table", [0.0] * 10), flat()])
    constant = [node("Identity", ["value"], "y")]
    write("constant_outside", constant, [declare("y")], [floats("value", [0.75] * 4)])
    # The weights depend on an input, so ONNX Runtime cannot fold them away while loading.
    product = [node("Mul", ["noise_scale", "weights"], "y")]
    weights = floats("weights", [0.125 * n for n in range(8)])
    write("external_data", product, [declare("y")], [weights], external="external_weights.data")


save_echoes()
save_variants()
