"""Generates the Kokoro echo networks next to this file, and the networks of the loader tests in
`crates/dengjen/core/tests/fixtures`.

`echo` returns its inputs as one float32 vector: the token ids, the first and last value of the
style row, then the speed.
"""

import pathlib
import shutil

import numpy as np
import onnx
from onnx import TensorProto as T
from onnx import helper, numpy_helper

HERE = pathlib.Path(__file__).resolve().parent
LOADER = HERE.parents[3] / "core/tests/fixtures"


def node(op, inputs, output, **attrs):
    return helper.make_node(op, inputs, [output], **attrs)


def const(name, value):
    return numpy_helper.from_array(np.array(value, dtype=np.int64), name=name)


def echo_nodes(ids, style, speed):
    return [
        node("Cast", [ids], "ids_f", to=T.FLOAT),
        node("Reshape", ["ids_f", "flat"], "ids_v"),
        node("Reshape", [style, "flat"], "style_v"),
        node("Gather", ["style_v", "ends"], "style_ends"),
        node("Concat", ["ids_v", "style_ends", speed], "audio", axis=0),
    ]


def save(name, names=("input_ids", "style", "speed")):
    ids, style, speed = names
    inputs = [
        helper.make_tensor_value_info(ids, T.INT64, [1, None]),
        helper.make_tensor_value_info(style, T.FLOAT, [1, 256]),
        helper.make_tensor_value_info(speed, T.FLOAT, [1]),
    ]
    outputs = [helper.make_tensor_value_info("audio", T.FLOAT, [None])]
    graph = helper.make_graph(
        echo_nodes(ids, style, speed),
        name,
        inputs,
        outputs,
        initializer=[const("flat", [-1]), const("ends", [0, 255])],
    )
    model = helper.make_model(graph, ir_version=10, opset_imports=[helper.make_opsetid("", 17)])
    onnx.checker.check_model(model)
    (HERE / f"{name}.onnx").write_bytes(model.SerializeToString())


def declare(name, elem=T.FLOAT, shape=(None,)):
    return helper.make_tensor_value_info(name, elem, list(shape))


def write(name, nodes, outputs, initializers=(), external=None):
    inputs = [
        declare("input_ids", T.INT64, (1, None)),
        declare("style", shape=(1, 256)),
        declare("speed", shape=(1,)),
    ]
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


def floats(name, values):
    return numpy_helper.from_array(np.array(values, dtype=np.float32), name=name)


def save_variants():
    flat = const("flat", [-1])
    write("echo_style", [node("Reshape", ["style", "flat"], "audio")], [declare("audio")], [flat])
    write(
        "two_outputs",
        [node("Identity", ["first_value"], "first"), node("Identity", ["second_value"], "second")],
        [declare("first"), declare("second")],
        [floats("first_value", [0.25] * 4), floats("second_value", [0.75] * 4)],
    )
    write(
        "int_output",
        [node("Identity", ["input_ids"], "audio")],
        [declare("audio", T.INT64, (1, None))],
    )
    write(
        "constant_outside",
        [node("Identity", ["value"], "audio")],
        [declare("audio")],
        [floats("value", [0.75] * 4)],
    )


def save_fails_on_high_ids():
    """Fails while running when a token id is 10 or more."""
    nodes = [
        node("Gather", ["table", "input_ids"], "looked_up"),
        node("Cast", ["input_ids"], "ids_f", to=T.FLOAT),
        node("Add", ["ids_f", "looked_up"], "sum"),
        node("Reshape", ["sum", "flat"], "audio"),
    ]
    inits = [floats("table", [0.0] * 10), const("flat", [-1])]
    write("fails_on_high_ids", nodes, [declare("audio")], inits)


def save_external_data():
    """The weights depend on an input, so ONNX Runtime cannot fold them away while loading."""
    nodes = [node("Mul", ["speed", "weights"], "audio")]
    weights = floats("weights", [0.125 * n for n in range(8)])
    write("external_data", nodes, [declare("audio")], [weights], "external_weights.data")


def external(name, location):
    """A tensor of 8 floats that lies in a separate file at `location`."""
    tensor = onnx.TensorProto(name=name, data_type=T.FLOAT, dims=[8])
    tensor.data_location = T.EXTERNAL
    for key, value in {"location": location, "offset": "0", "length": "32"}.items():
        tensor.external_data.add(key=key, value=value)
    return tensor


def write_loader(name, nodes, initializers=()):
    """Skips the ONNX checker, which refuses locations outside the folder of the network."""
    graph = helper.make_graph(
        nodes,
        name,
        [declare("speed", shape=(1,))],
        [declare("audio")],
        initializer=list(initializers),
    )
    model = helper.make_model(graph, ir_version=10, opset_imports=[helper.make_opsetid("", 17)])
    (LOADER / f"{name}.onnx").write_bytes(model.SerializeToString())


def save_external_locations():
    locations = {
        "external_parent": "../external_weights.data",
        "external_absolute": "/external_weights.data",
        "external_memory": "*/_ORT_MEM_ADDR_/*",
    }
    for name, location in locations.items():
        nodes = [node("Mul", ["speed", "weights"], "audio")]
        write_loader(name, nodes, [external("weights", location)])


def save_external_positions():
    """The weights lie outside the initializers of the main graph."""
    weights = external("weights", "external_weights.data")
    constant = [node("Constant", [], "weights", value=weights), node("Mul", ["speed", "weights"], "audio")]
    write_loader("external_constant", constant)
    branch = helper.make_graph(
        [node("Mul", ["speed", "weights"], "scaled")],
        "branch",
        [],
        [declare("scaled")],
        initializer=[weights],
    )
    condition = numpy_helper.from_array(np.array(True), name="condition")
    choice = node("If", ["condition"], "audio", then_branch=branch, else_branch=branch)
    write_loader("external_subgraph", [choice], [condition])


def copy_to_loader():
    for name in ["echo.onnx", "external_data.onnx", "external_weights.data"]:
        shutil.copyfile(HERE / name, LOADER / name)


save("echo")
save("echo_renamed", names=("tokens", "voice", "rate"))
save_variants()
save_fails_on_high_ids()
save_external_data()
save_external_locations()
save_external_positions()
copy_to_loader()
