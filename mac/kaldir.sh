#!/bin/bash
launchctl bootout "gui/$(id -u)/com.macwinportal.agent" 2>/dev/null
rm -rf "$HOME/Library/LaunchAgents/com.macwinportal.agent.plist" "$HOME/Applications/MacWinPortalAgent.app" "$HOME/Library/Caches/MacWinPortal"
[ ! -L "/Applications/MacWin Portal.app" ] || rm "/Applications/MacWin Portal.app"
echo "Kaldırıldı. Bağlantı kodu duruyor: ~/.macwinportal"
