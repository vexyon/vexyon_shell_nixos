#!/bin/sh
# Vexyon Guest Tools for Linux: sudo sh install.sh
exec "$(dirname "$0")/vexyon-guest" install "$@"
