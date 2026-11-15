"""Module entrypoint for `python -m cemp_python_worker`."""

from .host import main

if __name__ == "__main__":
    raise SystemExit(main())
