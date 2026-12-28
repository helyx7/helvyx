#!/bin/sh
# Stands in for systemctl, runuser and getent in tests/token.rs: notes its arguments and its environment.
{ echo "${0##*/} $*"; /usr/bin/env; } >> "$STUB_DIR/calls"
if [ -e "$STUB_DIR/broken" ]; then exit 5; fi
if [ "$1" = show ]; then /bin/cat "$STUB_DIR/show"; fi
