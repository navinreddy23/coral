#!/usr/bin/env bash
#
# Does a pinned ssh key actually decide which account git authenticates as?
#
# The engine's own tests answer that by asking ssh to resolve its identity list, which needs
# no server. This answers it the other way round, by standing a server up and seeing which
# account arrives — because the failure being guarded against is not a wrong identity list, it
# is a clone that succeeds as the wrong person and reports the repository as missing.
#
# Everything here is generated and thrown away: two dummy keys, a host key, an sshd on a high
# port, an ssh-agent of its own, and two bare repositories on this machine. No key, host or
# repository belonging to anybody is touched, and the agent is a separate process so the one
# the user is running is never added to.
set -euo pipefail

say() { printf '%s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

for tool in sshd ssh ssh-keygen ssh-agent ssh-add git; do
    command -v "$tool" >/dev/null 2>&1 || [ -x "/usr/sbin/$tool" ] \
        || { say "skipped: no $tool on this machine"; exit 0; }
done
SSHD=$(command -v sshd || echo /usr/sbin/sshd)

DIR=$(mktemp -d)
AGENT_PID=""
SSHD_PID=""
EXTRA_PIDS=""
cleanup() {
    [ -n "$SSHD_PID" ] && kill "$SSHD_PID" 2>/dev/null || true
    [ -n "$AGENT_PID" ] && kill "$AGENT_PID" 2>/dev/null || true
    for pid in $EXTRA_PIDS; do kill "$pid" 2>/dev/null || true; done
    rm -rf "$DIR"
}
trap cleanup EXIT

# ---------------------------------------------------------------- keys and repositories
mkdir -p "$DIR/keys" "$DIR/srv/alice" "$DIR/srv/bob"
for who in host alice bob; do
    ssh-keygen -q -t ed25519 -N '' -C "coral-fixture-$who" -f "$DIR/keys/$who"
done
chmod 600 "$DIR/keys/"*

# Only bob has the project. Alice reaching for it is the failure being reproduced: the clone
# authenticates perfectly well and is then told the repository does not exist.
git init -q --bare -b main "$DIR/srv/bob/project.git"
work="$DIR/work"
git init -q "$work"
git -C "$work" config user.email fixture@coral.test
git -C "$work" config user.name Fixture
echo hello > "$work/readme.md"
git -C "$work" add -A
git -C "$work" -c commit.gpgsign=false commit -qm "the commit only bob can see"
git -C "$work" push -q "$DIR/srv/bob/project.git" HEAD:refs/heads/main

# ------------------------------------------------------------------------------- the host
# One shell account, many git accounts, told apart by which key opened the connection. This is
# how a hosting provider does it, and it is what makes "the wrong key" show up as "no such
# repository" rather than as an authentication error.
cat > "$DIR/shim" <<'SHIM'
#!/usr/bin/env bash
set -euo pipefail
account="$1"
root="$(dirname "$0")/srv/$account"
verb=${SSH_ORIGINAL_COMMAND%% *}
path=${SSH_ORIGINAL_COMMAND#* }
path=${path//\'/}
# Which account each connection arrived as, for the sections that follow the key through every
# stage. One line per connection.
echo "$account $verb" >> "$(dirname "$0")/seen"
# And the key it arrived with, once sshd is told to say (ExposeAuthInfo, for the last sections).
if [ -n "${SSH_USER_AUTH:-}" ]; then
    { printf '%s ' "$account"; cat "$SSH_USER_AUTH"; } >> "$(dirname "$0")/auth" || true
fi
if [ ! -d "$root/$path" ]; then
    echo "ERROR: The project you were looking for could not be found." >&2
    exit 128
fi
exec "$verb" "$root/$path"
SHIM
chmod +x "$DIR/shim"

{
    printf 'command="%s alice",no-pty,no-agent-forwarding %s\n' "$DIR/shim" "$(cat "$DIR/keys/alice.pub")"
    printf 'command="%s bob",no-pty,no-agent-forwarding %s\n' "$DIR/shim" "$(cat "$DIR/keys/bob.pub")"
} > "$DIR/authorized_keys"
chmod 600 "$DIR/authorized_keys"

PORT=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')
cat > "$DIR/sshd_config" <<CONF
Port $PORT
ListenAddress 127.0.0.1
HostKey $DIR/keys/host
AuthorizedKeysFile $DIR/authorized_keys
PidFile $DIR/sshd.pid
UsePAM no
PasswordAuthentication no
KbdInteractiveAuthentication no
StrictModes no
LogLevel ERROR
CONF
"$SSHD" -f "$DIR/sshd_config" -D >"$DIR/sshd.log" 2>&1 &
SSHD_PID=$!
for _ in $(seq 1 40); do
    (exec 3<>/dev/tcp/127.0.0.1/"$PORT") 2>/dev/null && break
    sleep 0.25
done
kill -0 "$SSHD_PID" 2>/dev/null || { cat "$DIR/sshd.log" >&2; fail "sshd would not start"; }

# ------------------------------------------------------------------------------ the client
# An agent holding alice first, which is the part that makes this bug appear at all: ssh offers
# the identities the agent holds before the ones it was pointed at, in the agent's own order.
eval "$(ssh-agent -s -a "$DIR/agent.sock" 2>/dev/null)" >/dev/null
AGENT_PID=$SSH_AGENT_PID
SSH_ASKPASS_REQUIRE=never ssh-add -q "$DIR/keys/alice" "$DIR/keys/bob" 2>/dev/null

# And a config naming alice for this host, which is what somebody with two accounts writes.
cat > "$DIR/ssh_config" <<CONF
Host coral.test
    HostName 127.0.0.1
    Port $PORT
    User $(id -un)
    IdentityFile $DIR/keys/alice
    IdentitiesOnly yes
    StrictHostKeyChecking no
    UserKnownHostsFile /dev/null
CONF

# The user's config is at `-F` because ssh takes its own path from the passwd entry, not from
# the environment, so a test cannot move it. Same file, same level, same precedence.
alias_url="coral.test:project.git"
# What the alias stood for. A pinned repository has to say it in the URL, since `-F none` gives
# up the config that used to supply it.
direct_url="ssh://$(id -un)@127.0.0.1:$PORT/project.git"
# The host key is generated and thrown away with the rest, so there is nothing to remember.
throwaway="-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR"

attempt() {
    rm -rf "$DIR/out"
    GIT_SSH_COMMAND="$2" git clone -q "$1" "$DIR/out" 2>"$DIR/clone.err"
}

say "the host is up on 127.0.0.1:$PORT, with alice first in its own agent"

# 1. No pin at all. The config decides, the config says alice, and alice has nothing.
if attempt "$alias_url" "ssh -F $DIR/ssh_config"; then
    fail "alice should not be able to clone bob's project"
fi
grep -q "could not be found" "$DIR/clone.err" || fail "expected the host's own refusal"
say "ok   no pin: the config picks alice, and alice cannot see the project"

# 2. The pin Coral used to write. It loses to the config, which is the bug.
if attempt "$alias_url" "ssh -F $DIR/ssh_config -i $DIR/keys/bob -o IdentitiesOnly=yes"; then
    fail "the old command should have lost to the config, so this machine cannot show the bug"
fi
say "ok   old pin: -i and IdentitiesOnly=yes are not enough, alice still wins"

# 3. The pin Coral writes now.
attempt "$direct_url" "ssh -F none -i $DIR/keys/bob -o IdentitiesOnly=yes $throwaway" \
    || { cat "$DIR/clone.err" >&2; fail "the pinned key did not reach bob"; }
[ -f "$DIR/out/readme.md" ] || fail "cloned, but not bob's project"
say "ok   new pin: -F none makes the chosen key the only key, and bob's project arrives"

# 4. Fetching afterwards uses only what the clone recorded, which is what makes the pin stick.
git -C "$DIR/out" config core.sshCommand \
    "ssh -F none -i $DIR/keys/bob -o IdentitiesOnly=yes $throwaway"
git -C "$DIR/out" fetch -q origin || fail "a later fetch did not use the recorded key"
say "ok   a later fetch uses the key the clone recorded, with no help from the environment"

# 5. And the alias really is gone, which is the price the interface warns about.
if attempt "$alias_url" "ssh -F none -i $DIR/keys/bob -o IdentitiesOnly=yes $throwaway"; then
    fail "-F none should not have resolved the config's alias"
fi
say "ok   the price: a pinned repository no longer resolves a host alias from the config"

# --------------------------------------------------------------------------- submodules
# A submodule is a separate repository, and git clones it in a child process running in that
# submodule's own configuration. The `core.sshCommand` the superproject was cloned with is not
# part of it, so without help the submodule is reached as whoever the agent offers first.
bob_ssh="ssh -F none -i $DIR/keys/bob -o IdentitiesOnly=yes $throwaway"
alice_ssh="ssh -F none -i $DIR/keys/alice -o IdentitiesOnly=yes $throwaway"

git init -q --bare -b main "$DIR/srv/bob/tools.git"
tools="$DIR/toolwork"
git init -q -b main "$tools"
git -C "$tools" config user.email fixture@coral.test
git -C "$tools" config user.name Fixture
echo tools > "$tools/tool.txt"
git -C "$tools" add -A
git -C "$tools" -c commit.gpgsign=false commit -qm "the tool only bob can see"
git -C "$tools" push -q "$DIR/srv/bob/tools.git" HEAD:refs/heads/main
tools_head=$(git -C "$tools" rev-parse HEAD)

# A superproject naming it over ssh. The gitlink is written by hand rather than by `submodule
# add`, which would clone it here and prove nothing.
git init -q --bare -b main "$DIR/srv/bob/super.git"
sup="$DIR/superwork"
git init -q -b main "$sup"
git -C "$sup" config user.email fixture@coral.test
git -C "$sup" config user.name Fixture
printf '[submodule "vendor/tools"]\n\tpath = vendor/tools\n\turl = ssh://%s@127.0.0.1:%s/tools.git\n' \
    "$(id -un)" "$PORT" > "$sup/.gitmodules"
git -C "$sup" add .gitmodules
git -C "$sup" update-index --add --cacheinfo "160000,$tools_head,vendor/tools"
git -C "$sup" -c commit.gpgsign=false commit -qm "the superproject"
git -C "$sup" push -q "$DIR/srv/bob/super.git" HEAD:refs/heads/main

# A fresh clone of it each time, pinned the way Coral pins one, so each attempt starts from the
# state a user is actually in.
super_url="ssh://$(id -un)@127.0.0.1:$PORT/super.git"
fresh_super() {
    rm -rf "$DIR/super"
    GIT_SSH_COMMAND="$bob_ssh" git clone -q "$super_url" "$DIR/super" 2>"$DIR/clone.err" \
        || { cat "$DIR/clone.err" >&2; fail "the superproject itself did not clone"; }
    git -C "$DIR/super" config core.sshCommand "$bob_ssh"
}

# 6. The mechanism. The superproject's own command is made to record every time it is run; a
# submodule update then never runs it, which is the whole fault in one assertion.
fresh_super
cat > "$DIR/recorder" <<RECORD
#!/usr/bin/env bash
echo ran >> "$DIR/used"
exec $bob_ssh "\$@"
RECORD
chmod +x "$DIR/recorder"
git -C "$DIR/super" config core.sshCommand "$DIR/recorder"
rm -f "$DIR/used"
git -C "$DIR/super" submodule update --init >/dev/null 2>&1 || true
[ -s "$DIR/used" ] \
    && fail "the superproject's core.sshCommand reached the submodule; the bug is not present"
say "ok   a submodule reads none of the superproject's core.sshCommand"

# 7. What that costs. The environment stands for whatever the config and the agent would have
# decided on their own, which for somebody with two accounts is the wrong one.
fresh_super
if GIT_SSH_COMMAND="$alice_ssh" git -C "$DIR/super" submodule update --init \
    >/dev/null 2>"$DIR/sub.err"; then
    fail "alice should not be able to fetch bob's submodule"
fi
grep -q "could not be found" "$DIR/sub.err" \
    || { cat "$DIR/sub.err" >&2; fail "expected the host's own refusal"; }
say "ok   the wrong key reports a missing repository, never a wrong key"

# 8. The fix: the key in the environment, which is inherited by every git the update spawns.
fresh_super
GIT_SSH_COMMAND="$bob_ssh" git -C "$DIR/super" submodule update --init >/dev/null 2>"$DIR/sub.err" \
    || { cat "$DIR/sub.err" >&2; fail "the key in the environment did not reach the submodule"; }
[ -f "$DIR/super/vendor/tools/tool.txt" ] || fail "cloned, but not bob's tool"
say "ok   the key in the environment reaches the submodule's own clone"

# 9. And it has to be recorded there, because a fetch from inside the submodule is a git that
# reads only the submodule's configuration.
git -C "$DIR/super/vendor/tools" config core.sshCommand "$bob_ssh"
git -C "$DIR/super/vendor/tools" fetch -q origin \
    || fail "a fetch from inside the submodule did not use the key recorded there"
say "ok   a fetch from inside the submodule uses the key its own clone records"

# ------------------------------------------------------------------ coral's own command
# Everything above spells the command by hand. This runs the one Coral writes, for a key chosen
# from outside ~/.ssh: in a folder with a space in its name, and with no `.pub` beside it, which
# is how a key copied onto a Windows machine usually arrives.
if [ -n "${CORAL_BIN:-}" ]; then
    CORAL=$(cd "$(dirname "$CORAL_BIN")" && pwd)/$(basename "$CORAL_BIN")
    mkdir -p "$DIR/keys with space"
    cp "$DIR/keys/bob" "$DIR/keys with space/bob's key"
    chmod 600 "$DIR/keys with space/bob's key"

    # Coral's command is `ssh -F none ...`, which would read and write the real known_hosts. An
    # `ssh` earlier on PATH adds the throwaway host options first, where ssh lets them win, and
    # leaves every word of Coral's own command as it was.
    mkdir -p "$DIR/bin"
    printf '#!/usr/bin/env bash\nexec %s %s "$@"\n' "$(command -v ssh)" "$throwaway" > "$DIR/bin/ssh"
    chmod +x "$DIR/bin/ssh"

    # 10. A clone with the chosen key reaches bob, and the key is recorded as Coral spelled it.
    rm -rf "$DIR/into"
    mkdir -p "$DIR/into"
    PATH="$DIR/bin:$PATH" "$CORAL" clone "$direct_url" --into "$DIR/into" \
        --ssh-key "$DIR/keys with space/bob's key" --quiet >"$DIR/coral.out" 2>&1 \
        || { cat "$DIR/coral.out" >&2; fail "coral did not clone with a key from outside ~/.ssh"; }
    [ -f "$DIR/into/project/readme.md" ] || fail "coral cloned, but not bob's project"
    recorded=$(git -C "$DIR/into/project" config core.sshCommand)
    case "$recorded" in
        *"keys with space/bob'\''s key"*) ;;
        *) fail "the recorded command does not name the chosen key: $recorded" ;;
    esac
    say "ok   coral clones with a key from a folder with a space, with no .pub beside it"

    # 11. And a later fetch runs that recorded command, quoting and all, through git's own sh.
    PATH="$DIR/bin:$PATH" git -C "$DIR/into/project" fetch -q origin \
        || fail "a fetch with coral's recorded command did not reach bob"
    say "ok   a later fetch uses the command coral recorded"

    # 12. The same clone pinned to alice is refused by the host, although the agent holds bob
    # too. So it was the chosen key that reached bob above, not the agent's.
    rm -rf "$DIR/into"
    mkdir -p "$DIR/into"
    if PATH="$DIR/bin:$PATH" "$CORAL" clone "$direct_url" --into "$DIR/into" \
        --ssh-key "$DIR/keys/alice" --quiet >"$DIR/coral.out" 2>&1; then
        fail "coral cloned bob's project with alice's key"
    fi
    grep -q "could not be found" "$DIR/coral.out" \
        || { cat "$DIR/coral.out" >&2; fail "expected the host's own refusal"; }
    say "ok   the same command with alice's key is refused, so the chosen key is the one used"
else
    say "skipped: coral's own command (CORAL_BIN is not set; run it through just ssh-test)"
fi

# ------------------------------------------------------------------- first contact with a host
# Everything above tells ssh to accept any host and remember none, which is exactly why a clone
# of a host ssh had never seen was never tried: with no terminal to ask "continue connecting?",
# ssh refused it and the window said only "Could not read from remote repository". This half
# leaves strict checking as ssh ships it and gives it a known_hosts of its own, empty at first.
if [ -n "${CORAL_BIN:-}" ]; then
    : > "$DIR/known_hosts"
    : > "$DIR/plain_config"
    mkdir -p "$DIR/strict"
    # The isolated known_hosts first, where ssh lets it win. A config only when the command
    # brought none: Coral's pinned one says `-F none`, and the owner's must never be read.
    cat > "$DIR/strict/ssh" <<WRAP
#!/usr/bin/env bash
extra=(-o UserKnownHostsFile=$DIR/known_hosts -o GlobalKnownHostsFile=/dev/null)
case " \$* " in *" -F "*) ;; *) extra+=(-F $DIR/plain_config) ;; esac
exec $(command -v ssh) "\${extra[@]}" "\$@"
WRAP
    chmod +x "$DIR/strict/ssh"

    # No controlling terminal, as under a desktop launcher or on Windows, where Coral's ssh has
    # nowhere to ask but Coral itself.
    detached() {
        if command -v setsid >/dev/null 2>&1; then
            PATH="$DIR/strict:$PATH" setsid -w "$CORAL" "$@"
        else
            PATH="$DIR/strict:$PATH" "$CORAL" "$@"
        fi
    }
    # The one field of the JSON envelope a section asserts on.
    field() {
        python3 -c 'import json,sys
d = json.load(sys.stdin)
for k in sys.argv[1:]:
    d = d[k]
print(d)' "$@"
    }

    host="[127.0.0.1]:$PORT"
    fingerprint=$(ssh-keygen -lf "$DIR/keys/host.pub" | awk '{print $2}')
    bob_key="$DIR/keys/bob"
    fresh_into() { rm -rf "$DIR/into"; mkdir -p "$DIR/into"; }
    # Every connection since the mark arrived as bob, and there was at least one.
    only_bob_since() {
        local lines
        lines=$(tail -n +"$(($1 + 1))" "$DIR/seen")
        [ -n "$lines" ] || fail "$2: the host saw no connection at all"
        if grep -qv '^bob ' <<<"$lines"; then
            fail "$2: the host saw someone other than bob: $lines"
        fi
    }
    mark() { wc -l < "$DIR/seen"; }

    # 13. A clone of a host ssh has never seen stops, naming the key the host presented.
    fresh_into
    if detached --json clone "$direct_url" --into "$DIR/into" --ssh-key "$bob_key" --quiet \
        >"$DIR/first.json" 2>"$DIR/first.err"; then
        fail "a host ssh has never seen was connected to without anybody trusting it"
    fi
    [ "$(field error code < "$DIR/first.json")" = unknown_host_key ] \
        || { cat "$DIR/first.json" "$DIR/first.err" >&2; fail "expected unknown_host_key"; }
    [ "$(field error hostKey fingerprint < "$DIR/first.json")" = "$fingerprint" ] \
        || fail "the fingerprint reported is not the host's"
    [ "$(field error hostKey host < "$DIR/first.json")" = "$host" ] \
        || fail "the host reported is not the one connected to"
    [ ! -s "$DIR/known_hosts" ] || fail "a key was recorded that nobody trusted"
    say "ok   a host ssh has not seen is reported with the fingerprint it presented"

    # 14. Trusting some other fingerprint changes nothing: ssh compares, and records nothing.
    fresh_into
    if detached clone "$direct_url" --into "$DIR/into" --ssh-key "$bob_key" --quiet \
        --trust-host-key "$host=SHA256:notthehostskeynotthehostskeynotthehostskey0" \
        >"$DIR/wrong.out" 2>&1; then
        fail "a clone went ahead trusting a fingerprint that is not the host's"
    fi
    grep -q unknown_host_key "$DIR/wrong.out" || { cat "$DIR/wrong.out" >&2; fail "expected unknown_host_key"; }
    [ ! -s "$DIR/known_hosts" ] || fail "a key was recorded under the wrong fingerprint"
    say "ok   a fingerprint that is not the host's is refused, and nothing is recorded"

    # 15. Trusted, the clone goes ahead, and ssh itself records the key.
    fresh_into
    at=$(mark)
    detached clone "$direct_url" --into "$DIR/into" --ssh-key "$bob_key" --quiet \
        --trust-host-key "$host=$fingerprint" >"$DIR/trusted.out" 2>&1 \
        || { cat "$DIR/trusted.out" >&2; fail "the trusted clone failed"; }
    [ -f "$DIR/into/project/readme.md" ] || fail "cloned, but not bob's project"
    grep -q "^\[127.0.0.1\]:$PORT ssh-ed25519 " "$DIR/known_hosts" \
        || fail "ssh did not record the trusted key: $(cat "$DIR/known_hosts")"
    only_bob_since "$at" "the trusted clone"
    say "ok   trusted, the clone goes ahead as bob and ssh records the host"

    # 16. Every later stage offers the same key, with the agent holding alice first throughout.
    project="$DIR/pinned"
    mv "$DIR/into/project" "$project"
    git -C "$project" config user.email fixture@coral.test
    git -C "$project" config user.name Fixture
    at=$(mark)
    detached --repo "$project" fetch >"$DIR/stage.out" 2>&1 \
        || { cat "$DIR/stage.out" >&2; fail "fetch after first contact"; }
    detached --repo "$project" pull >"$DIR/stage.out" 2>&1 \
        || { cat "$DIR/stage.out" >&2; fail "pull after first contact"; }
    echo more >> "$project/readme.md"
    git -C "$project" -c commit.gpgsign=false commit -qam "a commit bob pushes"
    detached --repo "$project" push >"$DIR/stage.out" 2>&1 \
        || { cat "$DIR/stage.out" >&2; fail "push after first contact"; }
    detached --repo "$project" submodule-add "ssh://$(id -un)@127.0.0.1:$PORT/tools.git" \
        vendor/tools --ssh-key "$bob_key" >"$DIR/stage.out" 2>&1 \
        || { cat "$DIR/stage.out" >&2; fail "submodule add after first contact"; }
    [ -f "$project/vendor/tools/tool.txt" ] || fail "the submodule added is not bob's tool"
    fresh_into
    detached clone "$super_url" --into "$DIR/into" --ssh-key "$bob_key" --quiet \
        >"$DIR/stage.out" 2>&1 || { cat "$DIR/stage.out" >&2; fail "clone of the superproject"; }
    detached --repo "$DIR/into/super" submodule-init >"$DIR/stage.out" 2>&1 \
        || { cat "$DIR/stage.out" >&2; fail "submodule init after first contact"; }
    [ -f "$DIR/into/super/vendor/tools/tool.txt" ] || fail "the submodule initialised is not bob's tool"
    only_bob_since "$at" "fetch, pull, push, submodule add, clone and submodule init"
    grep -q '^bob git-receive-pack' "$DIR/seen" || fail "the push never reached the host"
    say "ok   fetch, pull, push, submodule add and submodule init all offer bob and only bob"

    # 17. With no key chosen at all the question is the same, and the agent's key goes ahead.
    : > "$DIR/known_hosts"
    bob_agent=$(SSH_AGENT_PID='' ssh-agent -s -a "$DIR/agent-bob.sock" 2>/dev/null)
    EXTRA_PIDS="${EXTRA_PIDS:-} $(sed -n 's/^SSH_AGENT_PID=\([0-9]*\);.*/\1/p' <<<"$bob_agent")"
    SSH_AUTH_SOCK="$DIR/agent-bob.sock" SSH_ASKPASS_REQUIRE=never ssh-add -q "$DIR/keys/bob" 2>/dev/null
    fresh_into
    if (export SSH_AUTH_SOCK="$DIR/agent-bob.sock"
        detached --json clone "$direct_url" --into "$DIR/into" --quiet) \
        >"$DIR/agent.json" 2>/dev/null; then
        fail "an agent clone reached a host nobody trusted"
    fi
    [ "$(field error code < "$DIR/agent.json")" = unknown_host_key ] \
        || { cat "$DIR/agent.json" >&2; fail "expected unknown_host_key with no key chosen"; }
    at=$(mark)
    (export SSH_AUTH_SOCK="$DIR/agent-bob.sock"
     detached clone "$direct_url" --into "$DIR/into" --quiet \
        --trust-host-key "$host=$fingerprint") >"$DIR/agent.out" 2>&1 \
        || { cat "$DIR/agent.out" >&2; fail "the trusted agent clone failed"; }
    only_bob_since "$at" "the agent clone"
    say "ok   with no key chosen, the same question, and the agent's key once trusted"

    # 18. A key with a passphrase that no agent holds still fails, and fails at once: Coral's
    # askpass answers only the question about a host, never a passphrase.
    ssh-keygen -q -t ed25519 -N 'a passphrase' -C coral-fixture-carol -f "$DIR/keys/carol"
    chmod 600 "$DIR/keys/carol"
    fresh_into
    session=$(command -v setsid || true)
    status=0
    (unset SSH_AUTH_SOCK
     PATH="$DIR/strict:$PATH" timeout 30 $session "$CORAL" clone "$direct_url" \
        --into "$DIR/into" --ssh-key "$DIR/keys/carol" --quiet) >"$DIR/carol.out" 2>&1 || status=$?
    [ "$status" -ne 0 ] || fail "a key with a passphrase was used with nobody to type it"
    [ "$status" -ne 124 ] || fail "a key with a passphrase hung instead of failing"
    grep -q "Permission denied (publickey)" "$DIR/carol.out" \
        || { cat "$DIR/carol.out" >&2; fail "ssh's own reason did not reach the message"; }
    say "ok   a passphrase nobody can type fails at once, and says why"

    # 19. https is untouched: with no credential it fails as it always did, and Coral's askpass,
    # which git would otherwise ask for a user name, says nothing.
    HTTP_PORT=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')
    python3 - "$HTTP_PORT" <<'PY' &
import http.server, sys
class Refuse(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(401)
        self.send_header("WWW-Authenticate", 'Basic realm="fixture"')
        self.end_headers()
    def log_message(self, *a):
        pass
http.server.HTTPServer(("127.0.0.1", int(sys.argv[1])), Refuse).serve_forever()
PY
    HTTP_PID=$!
    EXTRA_PIDS="${EXTRA_PIDS:-} $HTTP_PID"
    sleep 0.5
    fresh_into
    if detached clone "http://127.0.0.1:$HTTP_PORT/project.git" --into "$DIR/into" --quiet \
        >"$DIR/https.out" 2>&1; then
        fail "a clone needing a password went ahead without one"
    fi
    kill "$HTTP_PID" 2>/dev/null || true
    grep -q "terminal prompts disabled" "$DIR/https.out" \
        || { cat "$DIR/https.out" >&2; fail "expected git's own refusal"; }
    if grep -qi askpass "$DIR/https.out"; then
        cat "$DIR/https.out" >&2
        fail "git asked Coral's askpass for an https user name"
    fi
    say "ok   https is left as it was: no credential, git's own refusal, no askpass"

    # 20. A host whose key has changed is refused, loudly, and never offered for trust.
    kill "$SSHD_PID" 2>/dev/null || true
    wait "$SSHD_PID" 2>/dev/null || true
    rm -f "$DIR/keys/host" "$DIR/keys/host.pub"
    ssh-keygen -q -t ed25519 -N '' -C coral-fixture-host2 -f "$DIR/keys/host"
    "$SSHD" -f "$DIR/sshd_config" -D >"$DIR/sshd.log" 2>&1 &
    SSHD_PID=$!
    for _ in $(seq 1 40); do
        (exec 3<>/dev/tcp/127.0.0.1/"$PORT") 2>/dev/null && break
        sleep 0.25
    done
    # known_hosts still holds the key trusted above, which the host no longer presents.
    if detached --json --repo "$project" fetch >"$DIR/changed.json" 2>/dev/null; then
        fail "a host with a different key was fetched from"
    fi
    [ "$(field error code < "$DIR/changed.json")" = git_error ] \
        || { cat "$DIR/changed.json" >&2; fail "a changed key must not be offered for trust"; }
    field error message < "$DIR/changed.json" | grep -q "REMOTE HOST IDENTIFICATION HAS CHANGED" \
        || { cat "$DIR/changed.json" >&2; fail "the message does not say the key changed"; }
    say "ok   a changed host key is refused, says so, and is never offered for trust"
else
    say "skipped: first contact (CORAL_BIN is not set; run it through just ssh-test)"
fi


# ------------------------------------------------------------ which key ssh offered, logged
# What Coral says each connection offered and signed in with, against what the server saw:
# sshd at DEBUG1 logs every key put to it, and ExposeAuthInfo tells the shim which one it took.
# Coral reads ssh's own account through a relay put first on git's PATH, so this also checks
# that git, behind the relay, sees exactly what it saw before.
if [ -n "${CORAL_BIN:-}" ]; then
    kill "$SSHD_PID" 2>/dev/null || true
    wait "$SSHD_PID" 2>/dev/null || true
    sed -i.bak 's/^LogLevel ERROR$/LogLevel DEBUG1/' "$DIR/sshd_config"
    printf 'ExposeAuthInfo yes\nListenAddress 127.0.0.2\n' >> "$DIR/sshd_config"
    # A source that fails to sign in is locked out for a while from OpenSSH 9.8, which the
    # refusals below would trip; older sshd does not know the word.
    printf 'PerSourcePenalties no\n' >> "$DIR/sshd_config"
    "$SSHD" -t -f "$DIR/sshd_config" 2>/dev/null || sed -i.bak '/^PerSourcePenalties/d' "$DIR/sshd_config"
    # 127.0.0.2 is for the jump below, and only Linux answers on it unasked.
    "$SSHD" -t -f "$DIR/sshd_config" 2>/dev/null || sed -i.bak '/^ListenAddress 127.0.0.2$/d' "$DIR/sshd_config"
    "$SSHD" -f "$DIR/sshd_config" -D -E "$DIR/sshd-auth.log" &
    SSHD_PID=$!
    for _ in $(seq 1 40); do
        (exec 3<>/dev/tcp/127.0.0.1/"$PORT") 2>/dev/null && break
        sleep 0.25
    done
    kill -0 "$SSHD_PID" 2>/dev/null || { cat "$DIR/sshd-auth.log" >&2; fail "sshd would not start again"; }
    # sshd reads its configuration again on a HUP, under the same pid, once it listens again.
    reload_sshd() {
        kill -HUP "$SSHD_PID"
        sleep 1
        for _ in $(seq 1 40); do
            (exec 3<>/dev/tcp/127.0.0.1/"$PORT") 2>/dev/null && return
            sleep 0.25
        done
        fail "sshd did not come back after a reload"
    }

    # The throwaway host options again, without the level: the relay's own has to come first
    # to be ssh's, and a wrapper that puts one before it hides the connection. And by ssh's
    # own name, which is the name ssh gives the ssh it starts for a jump.
    printf '#!/usr/bin/env bash\nexec -a ssh %s %s "$@"\n' "$(command -v ssh)" \
        "-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null" > "$DIR/bin/ssh"
    # One that names ssh by its path, which a jump then runs without the relay.
    mkdir -p "$DIR/bypath"
    printf '#!/usr/bin/env bash\nexec %s %s "$@"\n' "$(command -v ssh)" \
        "-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null" > "$DIR/bypath/ssh"
    chmod +x "$DIR/bypath/ssh"

    ssh-keygen -q -t ed25519 -N '' -C coral-fixture-dave -f "$DIR/keys/dave"
    chmod 600 "$DIR/keys/dave"
    fp() { ssh-keygen -lf "$1" | awk '{print $2}'; }
    ALICE=$(fp "$DIR/keys/alice.pub"); BOB=$(fp "$DIR/keys/bob.pub"); DAVE=$(fp "$DIR/keys/dave.pub")
    pin() { printf "ssh -F none -i '%s' -o IdentitiesOnly=yes" "$DIR/keys/$1"; }

    # The keys sshd was offered since the mark, in order, and the one the shim was told about.
    # OpenSSH 10 names the method first: `userauth_pubkey: publickey test pkalg …`.
    offered_since() {
        tail -c +"$(($1 + 1))" "$DIR/sshd-auth.log" | grep -o 'userauth_pubkey: [a-z-]* *test pkalg [^ ]* pkblob [A-Z0-9-]* SHA256:[^ ]*' \
            | awk '{print $NF}' | tr '\n' ' ' | sed 's/ $//'
    }
    taken_since() {
        tail -n +"$(($1 + 1))" "$DIR/auth" 2>/dev/null | awk '{print $3 " " $4}' | while read -r kind blob; do
            printf '%s %s\n' "$kind" "$blob" | ssh-keygen -lf - | awk '{print $2}'
        done | tr '\n' ' ' | sed 's/ $//'
    }
    log_mark() { wc -c < "$DIR/sshd-auth.log"; }
    auth_mark() { [ -f "$DIR/auth" ] && wc -l < "$DIR/auth" || echo 0; }
    # What Coral's JSON says: for each connection, the fingerprints offered, then the one that
    # signed in, or the outcome's kind when none did.
    said() {
        python3 -c 'import json,sys
d = json.load(sys.stdin)["result"]
for c in d.get("ssh") or [c for t in d.get("tested", []) for c in t["connections"]]:
    o = c["outcome"]
    print(" ".join(k["fingerprint"] for k in c["offered"]), "|", o["key"]["fingerprint"] if o["kind"] == "signedIn" else o["kind"])'
    }

    rm -rf "$DIR/logged"
    PATH="$DIR/bin:$PATH" git clone -q -c core.sshCommand="$(pin bob)" "$direct_url" "$DIR/logged" 2>/dev/null \
        || fail "a plain clone for the logging sections"
    git -C "$DIR/logged" config user.email fixture@coral.test
    git -C "$DIR/logged" config user.name Fixture

    # 21. Pinned to bob: one key offered, bob, and bob is the key the server took.
    lm=$(log_mark); am=$(auth_mark)
    PATH="$DIR/bin:$PATH" "$CORAL" --json --repo "$DIR/logged" fetch >"$DIR/logged.json" 2>"$DIR/logged.err" \
        || { cat "$DIR/logged.json" "$DIR/logged.err" >&2; fail "the logged fetch"; }
    got=$(said < "$DIR/logged.json")
    [ "$got" = "$BOB | $BOB" ] || fail "coral said '$got' for a fetch pinned to bob"
    [ "$(offered_since "$lm")" = "$BOB" ] || fail "the server was offered '$(offered_since "$lm")', not bob alone"
    [ "$(taken_since "$am")" = "$BOB" ] || fail "the server took '$(taken_since "$am")', not bob"
    say "ok   a pinned fetch logs bob offered and bob signed in, as the server saw it"

    # 21b. A fetch of every remote is a connection each, and a push is one more.
    git -C "$DIR/logged" remote add second "$direct_url"
    lm=$(log_mark); am=$(auth_mark)
    PATH="$DIR/bin:$PATH" "$CORAL" --json --repo "$DIR/logged" fetch >"$DIR/logged.json" 2>/dev/null \
        || fail "the fetch of both remotes"
    got=$(said < "$DIR/logged.json" | tr '\n' ';')
    [ "$got" = "$BOB | $BOB;$BOB | $BOB;" ] || fail "coral said '$got' for two remotes"
    [ "$(offered_since "$lm")" = "$BOB $BOB" ] || fail "the server was offered '$(offered_since "$lm")'"
    [ "$(taken_since "$am")" = "$BOB $BOB" ] || fail "the server took '$(taken_since "$am")'"
    git -C "$DIR/logged" remote remove second
    git -C "$DIR/logged" checkout -q -b logged-push
    git -C "$DIR/logged" commit -q --allow-empty -m "logged push"
    lm=$(log_mark)
    PATH="$DIR/bin:$PATH" "$CORAL" --json --repo "$DIR/logged" push --set-upstream origin logged-push \
        >"$DIR/logged.json" 2>"$DIR/logged.err" || { cat "$DIR/logged.json" "$DIR/logged.err" >&2; fail "the logged push"; }
    [ "$(said < "$DIR/logged.json")" = "$BOB | $BOB" ] || fail "coral said '$(said < "$DIR/logged.json")' for a push"
    [ "$(offered_since "$lm")" = "$BOB" ] || fail "the server was offered '$(offered_since "$lm")' for the push"
    # A pull's outcome has no room for them, so they go to stderr after its progress.
    PATH="$DIR/bin:$PATH" "$CORAL" --json --repo "$DIR/logged" pull >"$DIR/logged.json" 2>"$DIR/logged.err" \
        || { cat "$DIR/logged.json" "$DIR/logged.err" >&2; fail "the logged pull"; }
    grep -q "$BOB); signed in with it" "$DIR/logged.err" || { cat "$DIR/logged.err" >&2; fail "the pull did not say bob signed in"; }
    say "ok   a fetch of two remotes logs both connections, and a push and a pull their own"

    # 22. No pin, an agent holding dave then bob: dave refused, bob taken, in that order. The
    # config names a key that is not there, so ssh's default files, the owner's, are never read.
    ssh-add -q -D 2>/dev/null
    SSH_ASKPASS_REQUIRE=never ssh-add -q "$DIR/keys/dave" "$DIR/keys/bob" 2>/dev/null
    printf 'IdentityFile %s\n' "$DIR/keys/none-such" > "$DIR/agent_config"
    git -C "$DIR/logged" config core.sshCommand "ssh -F $DIR/agent_config"
    lm=$(log_mark); am=$(auth_mark)
    PATH="$DIR/bin:$PATH" "$CORAL" --json --repo "$DIR/logged" fetch >"$DIR/logged.json" 2>"$DIR/logged.err" \
        || { cat "$DIR/logged.json" "$DIR/logged.err" >&2; fail "the agent fetch"; }
    got=$(said < "$DIR/logged.json")
    [ "$got" = "$DAVE $BOB | $BOB" ] || fail "coral said '$got' for the agent's dave then bob"
    [ "$(offered_since "$lm")" = "$DAVE $BOB" ] || fail "the server was offered '$(offered_since "$lm")'"
    [ "$(taken_since "$am")" = "$BOB" ] || fail "the server took '$(taken_since "$am")'"
    say "ok   the agent's keys are logged in the agent's order, the refused one and the taken one"

    # 23. Pinned to dave: refused, said so, and the fetch's own error is what it always was.
    git -C "$DIR/logged" config core.sshCommand "$(pin dave)"
    lm=$(log_mark)
    if PATH="$DIR/bin:$PATH" "$CORAL" --json --repo "$DIR/logged" fetch >"$DIR/logged.json" 2>"$DIR/logged.err"; then
        fail "dave fetched bob's project"
    fi
    grep -q "$DAVE); the server refused every key" "$DIR/logged.err" \
        || { cat "$DIR/logged.err" >&2; fail "a failed fetch did not say which key was refused"; }
    field error message < "$DIR/logged.json" | grep -q "Permission denied (publickey)" \
        || { cat "$DIR/logged.json" >&2; fail "ssh's refusal did not reach the message through the relay"; }
    [ "$(offered_since "$lm")" = "$DAVE" ] || fail "the server was offered '$(offered_since "$lm")', not dave"
    say "ok   a refused key fails as before, with ssh's own reason, and the server saw only dave"

    # 24. The key test, unsaved: bob reads it, alice signs in and cannot, dave is refused, and the
    # agent offers dave then bob. Nothing it tries is written to the repository.
    before=$(git -C "$DIR/logged" config core.sshCommand)
    for case in "bob:reads:$BOB | $BOB" "alice:cannotRead:$ALICE | $ALICE" "dave:refused:$DAVE | refused"; do
        who=${case%%:*}; rest=${case#*:}; want=${rest%%:*}; keys=${rest#*:}
        PATH="$DIR/bin:$PATH" "$CORAL" --json --repo "$DIR/logged" ssh-test origin --key "$DIR/keys/$who" \
            >"$DIR/tested.json" 2>"$DIR/tested.err" || { cat "$DIR/tested.json" "$DIR/tested.err" >&2; fail "ssh-test $who"; }
        verdict=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["result"]["tested"][0]["verdict"]["kind"])' < "$DIR/tested.json")
        [ "$verdict" = "$want" ] || fail "ssh-test --key $who said $verdict, not $want"
        got=$(said < "$DIR/tested.json")
        [ "$got" = "$keys" ] || fail "ssh-test --key $who logged '$got'"
    done
    # A key typed in a subfolder is read from there, as a path is: ssh runs at the top, where
    # `../../keys/bob` named nothing.
    mkdir -p "$DIR/logged/sub"
    (cd "$DIR/logged/sub" && PATH="$DIR/bin:$PATH" "$CORAL" --json ssh-test origin --key ../../keys/bob) \
        >"$DIR/tested.json" 2>"$DIR/tested.err" || { cat "$DIR/tested.json" "$DIR/tested.err" >&2; fail "ssh-test of a key typed in a subfolder"; }
    [ "$(said < "$DIR/tested.json")" = "$BOB | $BOB" ] || fail "ssh-test --key ../../keys/bob logged '$(said < "$DIR/tested.json")'"
    rmdir "$DIR/logged/sub"
    if PATH="$DIR/bin:$PATH" "$CORAL" --repo "$DIR/logged" ssh-test no-such --agent >"$DIR/tested.out" 2>&1; then
        fail "ssh-test of a remote that is not there passed"
    fi
    grep -q "not a remote" "$DIR/tested.out" || fail "ssh-test no-such said '$(cat "$DIR/tested.out")'"
    # A command of the repository's own that names no key is tested as written, not as a plain
    # `ssh`: run bare, the agent test read the ~/.ssh/config of whoever runs this, and passed
    # only because the agent's order happened to be the answer.
    git -C "$DIR/logged" config core.sshCommand "ssh -F $DIR/agent_config"
    PATH="$DIR/bin:$PATH" "$CORAL" --json --repo "$DIR/logged" ssh-test >"$DIR/tested.json" 2>/dev/null \
        || fail "ssh-test of the repository's own command"
    [ "$(said < "$DIR/tested.json")" = "$DAVE $BOB | $BOB" ] || fail "ssh-test logged '$(said < "$DIR/tested.json")'"
    python3 -c 'import json,sys; c=json.load(sys.stdin)["result"]["tested"][0]["command"]; sys.exit(0 if "agent_config" in c else 1)' \
        < "$DIR/tested.json" || fail "ssh-test did not run the repository's own command"
    git -C "$DIR/logged" config core.sshCommand "$before"
    [ "$(git -C "$DIR/logged" config core.sshCommand)" = "$before" ] || fail "the test changed the setting"
    say "ok   ssh-test: bob reads, alice cannot, dave is refused, a key typed in a subfolder is that folder's, the repository's command offers dave then bob"

    # 25. Behind the relay git sees what it saw without it: the same exit, output and errors,
    # for a key taken, a wrong account, a refusal, no answer, -q and LogLevel=ERROR.
    mkdir -p "$DIR/link"
    ln -sf "$CORAL" "$DIR/link/ssh"
    same_both_ways() {
        local name=$1 cmd=$2 url=$3 wrapper=${5:-$DIR/bin}
        mkdir -p "$DIR/trail-$name"
        for way in plain relay; do
            local path="$wrapper:$PATH" status=0
            [ "$way" = relay ] && path="$DIR/link:$path"
            (cd "$DIR" && PATH="$path" CORAL_SSH_TRAIL="$DIR/trail-$name" GIT_SSH_COMMAND="$cmd" \
                timeout 30 git ls-remote "$url") >"$DIR/$name.$way.out" 2>"$DIR/$name.$way.err" || status=$?
            echo "$status" >"$DIR/$name.$way.code"
        done
        for part in out err code; do
            cmp -s "$DIR/$name.plain.$part" "$DIR/$name.relay.$part" \
                || { diff "$DIR/$name.plain.$part" "$DIR/$name.relay.$part" >&2; fail "$name: git's $part differs behind the relay"; }
        done
        ls "$DIR/trail-$name"/*.log >/dev/null 2>&1 || [ "$4" = unwatched ] || fail "$name: nothing was logged"
    }
    same_both_ways taken "$(pin bob)" "$direct_url" watched
    same_both_ways wrong "$(pin alice)" "$direct_url" watched
    same_both_ways refused "$(pin dave)" "$direct_url" watched
    same_both_ways noanswer "$(pin bob) -o ConnectTimeout=5" "ssh://$(id -un)@127.0.0.1:1/project.git" watched
    same_both_ways quiet "$(pin dave) -q" "$direct_url" unwatched
    # Below INFO ssh is handed over untouched, since its log cannot tell an INFO line from an
    # error, and the trail says why there is nothing in it.
    same_both_ways errors-only "$(pin dave) -o LogLevel=ERROR" "$direct_url" unwatched
    ls "$DIR/trail-errors-only"/*.quiet >/dev/null 2>&1 || fail "errors-only: no mark saying why nothing was logged"
    ls "$DIR/trail-errors-only"/*.log >/dev/null 2>&1 && fail "errors-only: logged at a level that hides INFO"
    # A server's banner, which ssh prints from INFO up and not at ERROR, behind the relay too.
    printf 'CORAL-FIXTURE-BANNER\n' > "$DIR/banner"
    printf 'Banner %s\n' "$DIR/banner" >> "$DIR/sshd_config"
    reload_sshd
    (cd "$DIR" && PATH="$DIR/bin:$PATH" GIT_SSH_COMMAND="$(pin bob)" git ls-remote "$direct_url") >/dev/null 2>"$DIR/banner.err" || true
    grep -q CORAL-FIXTURE-BANNER "$DIR/banner.err" || fail "the server shows no banner to test with"
    same_both_ways banner "$(pin bob) -o LogLevel=ERROR" "$direct_url" unwatched
    sed -i.bak '/^Banner /d' "$DIR/sshd_config"
    reload_sshd
    # A wrapper on PATH that runs the first ssh that is not itself finds the relay, and the
    # relay must not hand it back to the wrapper. With the throwaway host options, so the
    # passwd home's known_hosts is never read.
    mkdir -p "$DIR/firstother"
    cat > "$DIR/firstother/ssh" <<'WRAP'
#!/usr/bin/env bash
me=$(readlink -f "$0")
IFS=:
for dir in $PATH; do
    if [ -x "$dir/ssh" ] && [ "$(readlink -f "$dir/ssh")" != "$me" ]; then
        exec -a ssh "$dir/ssh" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null "$@"
    fi
done
echo "no ssh" >&2; exit 127
WRAP
    chmod +x "$DIR/firstother/ssh"
    same_both_ways wrapped "$(pin bob)" "$direct_url" watched "$DIR/firstother"
    say "ok   behind the relay git sees what it saw without it, and every connection is logged"

    # 26. A jump on the way is logged as one, and none of its -v reaches git.
    if grep -q '^ListenAddress 127.0.0.2$' "$DIR/sshd_config"; then
        cat > "$DIR/jump_config" <<CONF
Host target
  HostName 127.0.0.2
  Port $PORT
  User $(id -un)
  ProxyJump $(id -un)@127.0.0.1:$PORT
Host *
  IdentityFile $DIR/keys/bob
  IdentitiesOnly yes
  StrictHostKeyChecking no
  UserKnownHostsFile /dev/null
CONF
        same_both_ways jump "ssh -F $DIR/jump_config" "ssh://target/project.git" watched
        grep -q debug "$DIR/jump.relay.err" && fail "the jump's -v reached git"
        [ "$(ls "$DIR/trail-jump"/*.log | wc -l)" -eq 2 ] || fail "the jump and the connection are two logs"
        grep -qh "channel_connect_stdio_fwd: 127.0.0.2:$PORT" "$DIR/trail-jump"/*.log || fail "the jump does not say where it went"
        # Through a wrapper that names ssh by its path, the jump runs without the relay. It is
        # not seen, and still says nothing it would not have said.
        same_both_ways jump-by-path "ssh -F $DIR/jump_config" "ssh://target/project.git" watched "$DIR/bypath"
        grep -q debug "$DIR/jump-by-path.relay.err" && fail "a jump run by path printed ssh's log into git's"
        say "ok   a ProxyJump is logged as the jump it was, and none of its log reaches git"
    else
        say "skipped: a ProxyJump (nothing answers on 127.0.0.2 here)"
    fi

    # 27. A master that persists does not hold git up, and the next connection says it rode on it.
    mkdir -p "$DIR/mux"
    git -C "$DIR/logged" config core.sshCommand \
        "$(pin bob) -o ControlMaster=auto -o ControlPath=$DIR/mux/%C -o ControlPersist=60"
    start=$(date +%s)
    PATH="$DIR/bin:$PATH" timeout 20 "$CORAL" --json --repo "$DIR/logged" fetch >"$DIR/logged.json" 2>/dev/null \
        || fail "a fetch that starts a persisting master did not return"
    [ $(($(date +%s) - start)) -lt 10 ] || fail "git waited for the persisting master"
    PATH="$DIR/bin:$PATH" timeout 20 "$CORAL" --json --repo "$DIR/logged" fetch >"$DIR/logged.json" 2>/dev/null \
        || fail "the fetch on the shared connection"
    [ "$(said < "$DIR/logged.json")" = " | reused" ] || fail "the second fetch said '$(said < "$DIR/logged.json")'"
    ssh -F none -o ControlPath="$DIR/mux/%C" -O exit -p "$PORT" "$(id -un)@127.0.0.1" 2>/dev/null || true
    say "ok   a persisting master does not hold git up, and the next fetch says it reused it"
else
    say "skipped: which key was offered (CORAL_BIN is not set; run it through just ssh-test)"
fi

say "passed"
