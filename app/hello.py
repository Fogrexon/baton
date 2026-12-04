"""最小のWindows向けコンソールアプリ雛形。

起動して1行表示して終わるだけ。
"""

import sys


def main() -> int:
    print("Hello, Windows! (win-dev 0.0.1)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
