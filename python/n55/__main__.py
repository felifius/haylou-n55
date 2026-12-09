import sys

if len(sys.argv) == 1 or sys.argv[1] == "gui":
    from .gui import run
    run()
else:
    from .cli import main
    raise SystemExit(main())
