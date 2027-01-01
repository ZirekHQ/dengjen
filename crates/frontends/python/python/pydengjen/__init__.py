# coding: utf-8

import os

_package_directory = os.path.dirname(os.path.abspath(__file__))

if not os.environ.get("DENGJEN_ESPEAKNG_DATA_DIRECTORY") and os.path.isdir(
    os.path.join(_package_directory, "espeak-ng-data")
):
    os.environ["DENGJEN_ESPEAKNG_DATA_DIRECTORY"] = _package_directory

if hasattr(os, "add_dll_directory"):
    os.add_dll_directory(_package_directory)

from .pydengjen import *

__doc__ = pydengjen.__doc__
if hasattr(pydengjen, "__all__"):
    __all__ = pydengjen.__all__
    