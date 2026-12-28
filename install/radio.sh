#!/bin/sh
# Enable the built-in radio without replacing a pre-provisioned connection.
/usr/sbin/rfkill unblock wifi || :
/usr/bin/nmcli radio wifi on || :
exit 0
