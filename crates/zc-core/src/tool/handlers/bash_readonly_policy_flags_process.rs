//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags-process.ts`:
//! the safe flags of process, network and tool inspection commands. Generated from the
//! original's values (spreads resolved) by lanes/t2/readonly_tables_gen.ts.

use super::bash_readonly_policy_types::FlagSet;

pub const DOCKER_INSPECT_SAFE_FLAGS: FlagSet = FlagSet {
    string: "-f --format --type",
    none: "-s --size",
    ..FlagSet::EMPTY
};
pub const DOCKER_LOGS_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-f -t --details --follow --timestamps",
    string: "-n --since --tail --until",
    ..FlagSet::EMPTY
};
pub const GH_JSON_REPO_FLAGS: FlagSet = FlagSet {
    string: "-R --repo --json",
    ..FlagSet::EMPTY
};
pub const GH_LIMIT_REPO_FLAGS: FlagSet = FlagSet {
    string: "-R --repo --json",
    number: "-L --limit",
    ..FlagSet::EMPTY
};
pub const GH_REPO_FLAGS: FlagSet = FlagSet {
    string: "-R --repo",
    ..FlagSet::EMPTY
};
pub const LSOF_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-? -C -E -F -H -K -L -N -O -P -Q -R -S -T -U -V -X -a -b -g -h -i -l -n -o -r -s -t -v -x",
    string: "-A -c -d -e -k -p -u",
    ..FlagSet::EMPTY
};
pub const MAN_SAFE_FLAGS: FlagSet = FlagSet {
    string: "-S -s",
    none: "-a -d -f -h -k -w --all --apropos --whatis",
    ..FlagSet::EMPTY
};
pub const NETSTAT_SAFE_FLAGS: FlagSet = FlagSet {
    string: "-I -f",
    none: "-L -a -g -i -l -m -n -r -s -v",
    ..FlagSet::EMPTY
};
pub const PGREP_SAFE_FLAGS: FlagSet = FlagSet {
    string: "-F -G -O -P -U -d -g -r -s -t -u --delimiter --euid --group --ns --nslist --older --parent --pgroup --pidfile --runstates --session --terminal --uid",
    none: "-L -V -a -c -f -i -l -n -o -v -w -x --count --exact --full --help --ignore-case --inverse --lightweight --list-full --list-name --logpidfile --newest --oldest --version",
    ..FlagSet::EMPTY
};
pub const PS_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-A -F -H -L -N -T -V -a -c -d -e -f -j -l -m -w -ww -y --deselect --forest --headers --help --info --no-headers --version",
    string: "-C -G -U -g -n -p -q -s -t -u --pid --quick-pid --sid --sort --tty --user",
    number: "--width",
    ..FlagSet::EMPTY
};
pub const PYRIGHT_SAFE_FLAGS: FlagSet = FlagSet {
    none: "--dependencies --outputjson --stats --verbose --version --warnings",
    string: "--level --pythonplatform --pythonversion",
    ..FlagSet::EMPTY
};
pub const SS_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-0 -4 -6 -E -H -M -O -S -V -Z -a -b -d -e -h -i -l -m -n -o -p -s -t -u -w -x -z --all --bpf --cgroup --contexts --context --dccp --events --extended --help --inet-sockopt --info --ipv4 --ipv6 --listening --memory --mptcp --no-header --numeric --oneline --options --packet --processes --raw --sctp --summary --tcp --tipc --tipcinfo --tos --udp --unix --version --vsock",
    string: "-A -f --family --query --socket",
    ..FlagSet::EMPTY
};
pub const TEST_SAFE_FLAGS: FlagSet = FlagSet {
    string: "-b -c -d -e -ef -eq -f -g -G -ge -gt -h -k -L -le -lt -N -n -ne -nt -O -ot -p -r -s -S -t -u -w -x -z",
    ..FlagSet::EMPTY
};
pub const TPUT_SAFE_FLAGS: FlagSet = FlagSet {
    string: "-T",
    none: "-V -x",
    ..FlagSet::EMPTY
};
