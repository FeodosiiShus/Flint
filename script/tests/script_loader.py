import importlib.machinery
import importlib.util
import sys
from pathlib import Path
from types import ModuleType

SCRIPT_DIRECTORY = Path(__file__).resolve().parent.parent


def load_script(name: str) -> ModuleType:
    module_name = name.replace("-", "_")
    loader = importlib.machinery.SourceFileLoader(module_name, str(SCRIPT_DIRECTORY / name))
    specification = importlib.util.spec_from_loader(module_name, loader)
    module = importlib.util.module_from_spec(specification)
    sys.modules[module_name] = module
    sys.dont_write_bytecode = True
    loader.exec_module(module)
    return module
