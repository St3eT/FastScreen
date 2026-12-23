# Helpers for the trials on a Mac.
say() { echo "::notice title=${TAG}mac::$*"; }
# Runs a command for at most $1 seconds.
limit() { perl -e 'alarm shift; exec @ARGV or die' "$@"; }
# Tells where the process $1 is waiting.
stack() {
  limit 20 sample "$1" 1 -mayDie -file /tmp/stack.txt > /dev/null 2>&1
  say "stack: $(grep -E '^ +[+!:| ]*[0-9]+ ' /tmp/stack.txt | sed -E 's/^[ +!:|]*//; s/\[0x[0-9a-f,]*\]//; s/  +/ /g' | cut -c1-110 | head -45 | tr '\n' '|')"
}
