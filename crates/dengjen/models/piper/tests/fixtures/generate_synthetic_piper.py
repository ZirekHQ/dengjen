







import numpy as np
from onnx import helper, TensorProto, numpy_helper

BATCH_OUTPUT_SAMPLES = 8000
ENCODER_NUM_FRAMES = 200
ENCODER_CHANNELS = 1
HOP_LENGTH = 256


def build_batch_model(path):
    input_ids = helper.make_tensor_value_info("input", TensorProto.INT64, [1, None])
    input_lengths = helper.make_tensor_value_info("input_lengths", TensorProto.INT64, [1])
    scales = helper.make_tensor_value_info("scales", TensorProto.FLOAT, [3])
    output = helper.make_tensor_value_info("output", TensorProto.FLOAT, [1, 1, BATCH_OUTPUT_SAMPLES])

    # Above the synth pipeline's trailing-silence trim threshold: a stub at
    # or below it gets trimmed to nothing before it reaches the CLI's
    # sample-count assertion.
    audio_const = numpy_helper.from_array(
        np.full((1, 1, BATCH_OUTPUT_SAMPLES), 0.5, dtype=np.float32), name="audio_const"
    )
    identity = helper.make_node("Identity", inputs=["audio_const"], outputs=["output"])

    graph = helper.make_graph(
        [identity],
        "synthetic_piper_batch",
        [input_ids, input_lengths, scales],
        [output],
        initializer=[audio_const],
    )
    model = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 17)])
    with open(path, "wb") as f:
        f.write(model.SerializeToString())


def build_piper_plus_model(path):
    """Eight-input Piper-Plus graph emitting `[sum(prosody_features) / 8, lid, sum(input) / 64, input_lengths]`."""
    int64, float32 = TensorProto.INT64, TensorProto.FLOAT
    inputs = [
        helper.make_tensor_value_info(name, elem_type, shape)
        for name, elem_type, shape in [
            ("input", int64, [1, None]),
            ("input_lengths", int64, [1]),
            ("scales", float32, [3]),
            ("sid", int64, [1]),
            ("lid", int64, [1]),
            ("prosody_features", int64, [1, None, 3]),
            ("speaker_embedding", float32, [1, 256]),
            ("speaker_embedding_mask", int64, [1, 1]),
        ]
    ]
    output = helper.make_tensor_value_info("output", float32, [1, 1, 4])
    initializers = [
        numpy_helper.from_array(np.array([0.125], dtype=np.float32), name="prosody_scale"),
        numpy_helper.from_array(np.array([0.015625], dtype=np.float32), name="input_scale"),
        numpy_helper.from_array(np.array([1], dtype=np.int64), name="shape_1"),
        numpy_helper.from_array(np.array([1, 1, 4], dtype=np.int64), name="out_shape"),
    ]
    nodes = [
        helper.make_node("ReduceSum", inputs=["prosody_features"], outputs=["prosody_sum"]),
        helper.make_node("Cast", inputs=["prosody_sum"], outputs=["prosody_float"], to=float32),
        helper.make_node("Reshape", inputs=["prosody_float", "shape_1"], outputs=["prosody_1d"]),
        helper.make_node("Mul", inputs=["prosody_1d", "prosody_scale"], outputs=["ch0"]),
        helper.make_node("Cast", inputs=["lid"], outputs=["ch1"], to=float32),
        helper.make_node("ReduceSum", inputs=["input"], outputs=["input_sum"]),
        helper.make_node("Cast", inputs=["input_sum"], outputs=["input_float"], to=float32),
        helper.make_node("Reshape", inputs=["input_float", "shape_1"], outputs=["input_1d"]),
        helper.make_node("Mul", inputs=["input_1d", "input_scale"], outputs=["ch2"]),
        helper.make_node("Cast", inputs=["input_lengths"], outputs=["ch3"], to=float32),
        helper.make_node("Concat", inputs=["ch0", "ch1", "ch2", "ch3"], outputs=["flat"], axis=0),
        helper.make_node("Reshape", inputs=["flat", "out_shape"], outputs=["output"]),
    ]
    graph = helper.make_graph(
        nodes, "synthetic_piper_plus", inputs, [output], initializer=initializers
    )
    opsets = [helper.make_opsetid("", 17)]
    model = helper.make_model(graph, opset_imports=opsets, ir_version=13)
    with open(path, "wb") as f:
        f.write(model.SerializeToString())


def build_encoder_model(path):
    input_ids = helper.make_tensor_value_info("input", TensorProto.INT64, [1, None])
    input_lengths = helper.make_tensor_value_info("input_lengths", TensorProto.INT64, [1])
    scales = helper.make_tensor_value_info("scales", TensorProto.FLOAT, [3])
    z_out = helper.make_tensor_value_info(
        "z", TensorProto.FLOAT, [1, ENCODER_CHANNELS, ENCODER_NUM_FRAMES]
    )
    y_mask_out = helper.make_tensor_value_info(
        "y_mask", TensorProto.FLOAT, [1, 1, ENCODER_NUM_FRAMES]
    )

    z_const = numpy_helper.from_array(
        np.zeros((1, ENCODER_CHANNELS, ENCODER_NUM_FRAMES), dtype=np.float32), name="z_const"
    )
    y_mask_const = numpy_helper.from_array(
        np.ones((1, 1, ENCODER_NUM_FRAMES), dtype=np.float32), name="y_mask_const"
    )
    z_identity = helper.make_node("Identity", inputs=["z_const"], outputs=["z"])
    y_mask_identity = helper.make_node("Identity", inputs=["y_mask_const"], outputs=["y_mask"])

    graph = helper.make_graph(
        [z_identity, y_mask_identity],
        "synthetic_piper_encoder",
        [input_ids, input_lengths, scales],
        [z_out, y_mask_out],
        initializer=[z_const, y_mask_const],
    )
    model = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 17)])
    with open(path, "wb") as f:
        f.write(model.SerializeToString())


def build_decoder_model(path):
    
    
    
    
    
    
    
    
    
    
    
    
    
    
    
    
    
    z_in = helper.make_tensor_value_info("z", TensorProto.FLOAT, [1, ENCODER_CHANNELS, None])
    y_mask_in = helper.make_tensor_value_info("y_mask", TensorProto.FLOAT, [1, 1, None])
    output = helper.make_tensor_value_info("output", TensorProto.FLOAT, [1, 1, None])

    hop_length_const = numpy_helper.from_array(
        np.array([HOP_LENGTH], dtype=np.int64), name="hop_length_const"
    )
    leading_dims_const = numpy_helper.from_array(
        np.array([1, 1], dtype=np.int64), name="leading_dims_const"
    )
    time_index_const = numpy_helper.from_array(np.array([2], dtype=np.int64), name="time_index_const")
    squeeze_axes_const = numpy_helper.from_array(np.array([0], dtype=np.int64), name="squeeze_axes_const")
    range_start_const = numpy_helper.from_array(np.array(0, dtype=np.int64), name="range_start_const")
    range_delta_const = numpy_helper.from_array(np.array(1, dtype=np.int64), name="range_delta_const")

    z_shape = helper.make_node("Shape", inputs=["z"], outputs=["z_shape"])
    time_dim = helper.make_node(
        "Gather", inputs=["z_shape", "time_index_const"], outputs=["time_dim"]
    )
    samples_dim = helper.make_node(
        "Mul", inputs=["time_dim", "hop_length_const"], outputs=["samples_dim"]
    )
    out_shape = helper.make_node(
        "Concat", inputs=["leading_dims_const", "samples_dim"], outputs=["out_shape"], axis=0
    )
    samples_dim_scalar = helper.make_node(
        "Squeeze", inputs=["samples_dim", "squeeze_axes_const"], outputs=["samples_dim_scalar"]
    )
    ramp = helper.make_node(
        "Range",
        inputs=["range_start_const", "samples_dim_scalar", "range_delta_const"],
        outputs=["ramp"],
    )
    ramp_float = helper.make_node("Cast", inputs=["ramp"], outputs=["ramp_float"], to=TensorProto.FLOAT)
    reshape_output = helper.make_node(
        "Reshape", inputs=["ramp_float", "out_shape"], outputs=["output"]
    )

    graph = helper.make_graph(
        [z_shape, time_dim, samples_dim, out_shape, samples_dim_scalar, ramp, ramp_float, reshape_output],
        "synthetic_piper_decoder",
        [z_in, y_mask_in],
        [output],
        initializer=[
            hop_length_const,
            leading_dims_const,
            time_index_const,
            squeeze_axes_const,
            range_start_const,
            range_delta_const,
        ],
    )
    model = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 17)])
    with open(path, "wb") as f:
        f.write(model.SerializeToString())


def build_prosody_encoder_model(path):
    """Encoder whose frame `i` holds `i + sum(prosody_features)`."""
    int64, float32 = TensorProto.INT64, TensorProto.FLOAT
    inputs = [
        helper.make_tensor_value_info(name, elem_type, shape)
        for name, elem_type, shape in [
            ("input", int64, [1, None]),
            ("input_lengths", int64, [1]),
            ("scales", float32, [3]),
            ("prosody_features", int64, [1, None, 3]),
        ]
    ]
    frames = [1, ENCODER_CHANNELS, ENCODER_NUM_FRAMES]
    outputs = [
        helper.make_tensor_value_info("z", float32, frames),
        helper.make_tensor_value_info("y_mask", float32, [1, 1, ENCODER_NUM_FRAMES]),
    ]
    ramp = np.arange(ENCODER_NUM_FRAMES, dtype=np.float32).reshape(frames)
    constants = [
        numpy_helper.from_array(ramp, name="ramp"),
        numpy_helper.from_array(np.ones(frames, dtype=np.float32), name="ones"),
    ]
    nodes = [
        helper.make_node("ReduceSum", inputs=["prosody_features"], outputs=["total"]),
        helper.make_node("Cast", inputs=["total"], outputs=["total_float"], to=float32),
        helper.make_node("Add", inputs=["ramp", "total_float"], outputs=["z"]),
        helper.make_node("Identity", inputs=["ones"], outputs=["y_mask"]),
    ]
    graph = helper.make_graph(
        nodes, "synthetic_piper_prosody_encoder", inputs, outputs, initializer=constants
    )
    opsets = [helper.make_opsetid("", 17)]
    model = helper.make_model(graph, opset_imports=opsets, ir_version=13)
    with open(path, "wb") as f:
        f.write(model.SerializeToString())


def build_upsampling_decoder_model(path):
    """Decoder that masks `z` with `y_mask` and repeats each frame for `HOP_LENGTH` samples."""
    float32 = TensorProto.FLOAT
    inputs = [
        helper.make_tensor_value_info("z", float32, [1, ENCODER_CHANNELS, None]),
        helper.make_tensor_value_info("y_mask", float32, [1, 1, None]),
    ]
    output = helper.make_tensor_value_info("output", float32, [1, 1, None])
    constants = [
        numpy_helper.from_array(np.array([3], dtype=np.int64), name="sample_axis"),
        numpy_helper.from_array(np.array([1, 1, 1, HOP_LENGTH], dtype=np.int64), name="repeats"),
        numpy_helper.from_array(np.array([1, 1, -1], dtype=np.int64), name="out_shape"),
    ]
    nodes = [
        helper.make_node("Mul", inputs=["z", "y_mask"], outputs=["masked"]),
        helper.make_node("Unsqueeze", inputs=["masked", "sample_axis"], outputs=["framed"]),
        helper.make_node("Expand", inputs=["framed", "repeats"], outputs=["repeated"]),
        helper.make_node("Reshape", inputs=["repeated", "out_shape"], outputs=["output"]),
    ]
    graph = helper.make_graph(
        nodes, "synthetic_piper_upsampling_decoder", inputs, [output], initializer=constants
    )
    opsets = [helper.make_opsetid("", 17)]
    model = helper.make_model(graph, opset_imports=opsets, ir_version=13)
    with open(path, "wb") as f:
        f.write(model.SerializeToString())


if __name__ == "__main__":
    import pathlib

    fixtures_dir = pathlib.Path(__file__).parent
    build_batch_model(fixtures_dir / "synthetic_piper_batch.onnx")
    build_encoder_model(fixtures_dir / "synthetic_piper_encoder.onnx")
    build_decoder_model(fixtures_dir / "synthetic_piper_decoder.onnx")
    build_piper_plus_model(fixtures_dir / "synthetic_piper_plus.onnx")
    build_prosody_encoder_model(fixtures_dir / "synthetic_piper_prosody_encoder.onnx")
    build_upsampling_decoder_model(fixtures_dir / "synthetic_piper_upsampling_decoder.onnx")
    print(
        "Wrote the synthetic_piper_"
        "{batch,encoder,decoder,plus,prosody_encoder,upsampling_decoder}.onnx fixtures"
    )
