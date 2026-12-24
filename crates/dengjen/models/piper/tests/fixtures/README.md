# Piper test fixtures

Small synthetic ONNX graphs for the Piper tests. They hold no trained weights, no recorded voice and no eSpeak NG output.

- **Source:** two scripts in this directory build every `.onnx` file and `external_weights.data`. `generate_synthetic_piper.py` builds the `synthetic_piper_*` files. `generate_echo_models.py` builds all the others.
- **Licence:** GPL-3.0-or-later, the licence of this repository.

Do not edit a fixture by hand. Change its script and run it again. Both scripts need the Python packages `numpy` and `onnx`.
