set -eu
for port in 5443 50002; do
  if nc -z 127.0.0.1 "$port"; then echo "Test requires free port $port"; exit 1; fi
done
umask 077
dir=$(mktemp -d)
cleanup() {
  if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi
  rm -rf "$dir"
}
trap cleanup EXIT
cp tests/dashboard-browser.cjs "$dir/"
unset VALOR_ADMIN_PASS INBOUND_WEBHOOK_SECRET VALOR_ADMIN_USER
cp -R src server index.html package.json vite.config.ts tsconfig*.json *.js "$dir/"
ln -s "$PWD/node_modules" "$dir/node_modules"
ln -s "$PWD/public" "$dir/public"
cd "$dir"
node -e "for(const k of ['VALOR_ADMIN_PASS','INBOUND_WEBHOOK_SECRET'])console.log(k+'='+require('crypto').randomBytes(32).toString('hex'))" >.env
export HOST=127.0.0.1 PORT=5443 PORT_BACKEND=50002
unset DATABASE_URL REDIS_URL POSTGRES_PASSWORD PGPASSWORD DB_PASSWORD REDIS_PASSWORD
node start-app.js > "$dir/server.log" 2>&1 &
pid=$!
for i in {1..25}; do if curl -kfsS https://127.0.0.1:5443/api/storage/status 2>/dev/null | grep -q '"storageMode":"local"'; then break; fi; sleep .3; done
kill -0 $pid
curl -kfsS https://127.0.0.1:5443/api/storage/status | python3 -c 'import sys,json;d=json.load(sys.stdin);assert d["storageMode"]=="local" and not d["postgres"]["connected"] and not d["redis"]["connected"];print("SQLite only")'
sqlite3 .valor_data/valor.db "INSERT INTO profiles(userId,name) VALUES ('qa-profile','QA viewer')"
node dashboard-browser.cjs
test "$(sqlite3 .valor_data/valor.db 'SELECT count(device_id) FROM analytics_sessions')" -gt 0
if grep -q '\[ERROR\]' server.log; then echo "Dashboard server logged errors"; exit 1; fi
