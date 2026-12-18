#!/bin/bash
set -euo pipefail
export GSK_RENDERER=cairo
export XDG_CONFIG_HOME="$RUNNER_TEMP/ui-smoke"
mkdir -p "$XDG_CONFIG_HOME"
target/release/pixiu-ui &
pid=$!
trap 'kill "$pid" || true' EXIT
for _ in {1..20}; do
    if win=$(xdotool search --onlyvisible --name '^Pixiu$' | head -1) && [[ -n "$win" ]]; then
        sleep 2
        import -window "$win" desktop.png
        xdotool windowsize "$win" 410 780
        sleep 1
        import -window "$win" compact.png
        for page in 0:overview 1:devices 2:exits 3:policy 4:settings; do
            xdotool mousemove --window "$win" "$((45+80*${page%:*}))" 744 click 1
            sleep 1
            import -window "$win" "${page#*:}.png"
        done
        kill -0 "$pid"
        exit 0
    fi
    sleep 1
done
exit 1
