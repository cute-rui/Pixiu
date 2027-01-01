#!/bin/bash
set -euo pipefail
export GSK_RENDERER=cairo
export XDG_CONFIG_HOME="$RUNNER_TEMP/ui-smoke"
mkdir -p "$XDG_CONFIG_HOME"
mkdir -p "$XDG_CONFIG_HOME/pixiu-native"
cat > "$XDG_CONFIG_HOME/pixiu-native/profile.yaml" <<'EOF'
proxies:
  - {name: West, type: http, server: proxy.example.org, port: 443}
  - {name: Local, type: socks5, server: 192.0.2.1, port: 1080}
EOF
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
