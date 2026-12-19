import sys

import resvg_py


def main() -> None:
    size = int(sys.argv[1])
    svg = sys.stdin.read()
    sys.stdout.buffer.write(
        resvg_py.svg_to_bytes(svg_string=svg, width=size, height=size, skip_system_fonts=True)
    )


if __name__ == "__main__":
    main()
