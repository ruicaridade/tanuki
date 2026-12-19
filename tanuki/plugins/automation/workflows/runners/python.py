import json
import runpy
import sys
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory


def run(source: str, inputs: str) -> None:
    with TemporaryDirectory() as directory, redirect_stdout(sys.stderr):
        script = Path(directory) / "step.py"
        script.write_text(data=source, encoding="utf-8")
        module = runpy.run_path(path_name=str(script))
        result = module["main"](json.loads(inputs))

    json.dump(obj={"text": result} if isinstance(result, str) else result, fp=sys.stdout, allow_nan=False)


if __name__ == "__main__":
    run(source=sys.argv[1], inputs=sys.argv[2])
