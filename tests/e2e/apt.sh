#!/usr/bin/env bash
# The apt channel end to end, in Docker, nothing published: .deb files and a signed repository (throwaway ed25519
# key) are built by a Debian 13 "publisher"; clean clients add it the documented way (deb822 + Signed-By), then:
#   apt install -> the README's setup block, pasted twice into a shell already open, gives one rc line and a working
#   cdj in that shell (bash; zsh and fish on one client) -> the publisher adds a newer version -> apt upgrade takes
#   it. A client pinned to another key must refuse the repository. Ubuntu 25.10 (0750 home) runs the README's .deb
#   block and zsh setup block as a sudo user in zsh (no interactive_comments): no "_apt" notice, no shell error.
# Clients: Debian 11 (glibc floor, gpgv), Debian 13 (apt 3 / sqv, the strict signature policy), Ubuntu 24.04, 25.10.
#   bash tests/e2e/apt.sh      (first: bash packaging/build-release.sh)
set -uo pipefail
R=$(cd -- "$(dirname -- "$0")/../.." && pwd); V=$(cat "$R/VERSION"); V2="$V+up1"
W=$(mktemp -d "$R/.e2e.XXXXXX"); C=(); rc=0   # in the checkout: colima mounts only $HOME (not $TMPDIR)
cleanup() { [ ${#C[@]} -eq 0 ] || docker rm -f "${C[@]}" >/dev/null; rm -rf "$W"; }; trap cleanup EXIT
ok() { if [ "$2" = "$3" ]; then echo "PASS $1"; else echo "FAIL $1: got '$2' want '$3'"; rc=1; fi; }

docker build -q -t cdj-apt-pub - >/dev/null <<'EOF' || exit 1
FROM debian:13-slim
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends apt-utils gnupg >/dev/null
EOF
for i in debian:11 debian:13 ubuntu:24.04 ubuntu:25.10; do docker pull -q "$i" >/dev/null || exit 1; done
pub() { docker run --rm -u "$(id -u):$(id -g)" -e HOME=/w -e GNUPGHOME=/w/gnupg -e CDJ_APT_KEY=cdj@invalid \
  -v "$R:/r:ro" -v "$W:/w" cdj-apt-pub bash -ec "$1"; }
pub 'mkdir -m700 /w/gnupg
  for k in cdj other; do gpg -q --batch --passphrase "" --quick-gen-key "$k test <$k@invalid>" ed25519 sign never; done
  gpg -q --armor --export other@invalid >/w/other.asc
  bash /r/packaging/build-deb.sh /w/v1 >/dev/null; bash /r/packaging/apt-repo.sh /w/repo /w/v1/*.deb' || exit 1
ok deb-files "$(cd "$W/repo/pool/main/c/cdj" && ls)" "cdj_${V}_amd64.deb
cdj_${V}_arm64.deb"

# the documented user setup; `apt-get update` only of this source (no network, so no distro mirror noise)
add_repo() { docker exec "$1" sh -c "mkdir -p /etc/apt/keyrings && cp $2 /etc/apt/keyrings/cdj.asc
  printf 'Types: deb\nURIs: file:/repo\nSuites: stable\nComponents: main\nSigned-By: /etc/apt/keyrings/cdj.asc\n' \
    >/etc/apt/sources.list.d/cdj.sources"; }
upd() { docker exec "$1" apt-get update -o Dir::Etc::sourcelist=sources.list.d/cdj.sources \
  -o Dir::Etc::sourceparts=- -o APT::Get::List-Cleanup=0 2>&1; }
ver() { docker exec "$1" dpkg-query -W -f='${Version}' cdj 2>/dev/null; }
use() { docker exec -u u "$1" "$2" -ic "cdj x >/dev/null && echo \$PWD" 2>/dev/null | tail -n1; }   # $2: a shell
# the README's code block that contains $1, verbatim (its first line, the language, dropped); the setup blocks
readme() { awk -v RS='```' -v k="$1" 'NR % 2 == 0 && index($0, k)' "$R/README.md" | sed 1d; }
RC=$(readme '>>~/.bashrc'); ZRC=$(readme '>>~/.zshrc'); FRC=$(readme '>>$__fish_config_dir')
ok readme-setup-lines "$(wc -l <<<"$RC") $(wc -l <<<"$ZRC") $(wc -l <<<"$FRC")" "2 2 2"
# $3 pasted twice into one open interactive shell $2 (its rc file read before the line existed), then cdj in it
in_shell() { docker exec -i -u u "$1" "$2" -i <<<"$3
$3
cdj x >/dev/null && echo \"=\$PWD\"" 2>&1; }
landed() { grep -o '=/.*' <<<"$1" | tail -n1 | cut -c2-; }   # a prompt may precede the line (zsh)
rclines() { docker exec -u u "$1" grep -c 'cdj-scan init' "/home/u/$2"; }
errs() { grep -ciE 'not found|parse error|unknown command|unmatched|syntax error' <<<"$1"; }   # a pasted line failed

for img in debian:11 debian:13 ubuntu:24.04; do
  c=$(docker run -d -v "$W/repo:/repo:ro" "$img" sleep infinity) || { rc=1; continue; }; C+=("$c")
  add_repo "$c" /repo/cdj.asc
  out=$(upd "$c"); ok "$img:update-clean" "$(grep -cE '^(W|E|Err):' <<<"$out")" 0
  [ "$rc" = 0 ] || grep -E '^(W|E|Err):' <<<"$out"
  docker exec "$c" sh -c 'DEBIAN_FRONTEND=noninteractive apt-get install -y -qq cdj >/dev/null 2>&1'
  ok "$img:installed" "$(ver "$c")" "$V"
  docker exec "$c" sh -c 'useradd -m -s /bin/bash u && su u -c "mkdir -p ~/p/x.1"'
  out=$(in_shell "$c" bash "$RC"); ok "$img:bash-open-shell" "$(landed "$out")" /home/u/p/x.1
  ok "$img:bash-paste-clean" "$(errs "$out")" 0
  ok "$img:bash-rc-once" "$(rclines "$c" .bashrc)" 1
  ok "$img:bash-new-shell" "$(use "$c" bash)" /home/u/p/x.1
  if [ "$img" = debian:13 ]; then   # zsh and fish from the distro mirror (network)
    docker exec "$c" sh -c 'apt-get update -qq >/dev/null 2>&1; apt-get install -y -qq zsh fish >/dev/null 2>&1
      su u -c "touch ~/.zshrc"'
    out=$(in_shell "$c" zsh "$ZRC"); ok "$img:zsh-open-shell" "$(landed "$out")" /home/u/p/x.1
    ok "$img:zsh-paste-clean" "$(errs "$out")" 0
    ok "$img:zsh-rc-once" "$(rclines "$c" .zshrc)" 1
    ok "$img:zsh-new-shell" "$(use "$c" zsh)" /home/u/p/x.1
    out=$(in_shell "$c" fish "$FRC"); ok "$img:fish-open-shell" "$(landed "$out")" /home/u/p/x.1
    ok "$img:fish-paste-clean" "$(errs "$out")" 0
    ok "$img:fish-rc-once" "$(rclines "$c" .config/fish/config.fish)" 1
    ok "$img:fish-new-shell" "$(use "$c" fish)" /home/u/p/x.1
  fi
done

# a newer version appears in the repository; apt upgrade takes it on every client
pub "bash /r/packaging/build-deb.sh /w/v2 '$V2' >/dev/null; bash /r/packaging/apt-repo.sh /w/repo /w/v2/*.deb" || exit 1
for c in "${C[@]}"; do
  img=$(docker inspect -f '{{.Config.Image}}' "$c")
  upd "$c" >/dev/null; docker exec "$c" sh -c 'DEBIAN_FRONTEND=noninteractive apt-get upgrade -y -qq >/dev/null 2>&1'
  ok "$img:upgraded" "$(ver "$c")" "$V2"
  ok "$img:works-after-upgrade" "$(use "$c" bash)" /home/u/p/x.1
done

# the README's .deb block, then its zsh block, in zsh as a sudo user with a 0750 home (Ubuntu >= 21.04), the download
# replaced by a copy
c=$(docker run -d -v "$W/v1:/deb:ro" ubuntu:25.10 sleep infinity); C+=("$c")
docker exec "$c" sh -c 'apt-get update -qq >/dev/null 2>&1; apt-get install -y -qq sudo zsh >/dev/null 2>&1
  # apt must not read the pasted lines as answers; quiet 0: off a tty apt is quiet and hides its notices
  printf "APT::Get::Assume-Yes \"true\";\nquiet \"0\";\n" >/etc/apt/apt.conf.d/90test
  useradd -m -s /bin/bash u && chmod 750 /home/u && echo "u ALL=(ALL) NOPASSWD:ALL" >/etc/sudoers.d/u
  su u -c "mkdir -p ~/p/x.1; touch ~/.zshrc"'
blk=$(readme mktemp | sed 's|^curl .*|cp /deb/cdj_'"$V"'_$(dpkg --print-architecture).deb "$f"|')
out=$(in_shell "$c" zsh "$blk
$ZRC")
ok ubuntu:25.10:deb-installed "$(ver "$c")" "$V"
ok ubuntu:25.10:deb-no-_apt-notice "$(grep -c "accessed by user '_apt'" <<<"$out")" 0
ok ubuntu:25.10:deb-paste-clean "$(errs "$out")" 0
ok ubuntu:25.10:deb-open-shell "$(landed "$out")" /home/u/p/x.1
ok ubuntu:25.10:deb-rc-once "$(rclines "$c" .zshrc)" 1
ok ubuntu:25.10:deb-tmp-clean "$(docker exec "$c" sh -c 'ls /tmp/*.deb 2>/dev/null | wc -l')" 0

# pinned to another key: the repository is refused and nothing installs
c=$(docker run -d -v "$W/repo:/repo:ro" -v "$W/other.asc:/other.asc:ro" debian:13 sleep infinity); C+=("$c")
add_repo "$c" /other.asc
out=$(upd "$c"); ok wrong-key-refused "$(grep -qE 'NO_PUBKEY|not signed' <<<"$out" && echo yes)" yes
docker exec "$c" apt-get install -y -qq cdj >/dev/null 2>&1; ok wrong-key-no-install "$?" 100
exit $rc
