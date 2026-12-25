#!/bin/bash
launchctl bootout "gui/$(id -u)/com.macwinportal.agent" 2>/dev/null
rm -rf "$HOME/Library/LaunchAgents/com.macwinportal.agent.plist" "$HOME/Applications/MacWinPortalAgent.app" "$HOME/Library/Caches/MacWinPortal"
echo "Kaldırıldı. Bağlantı kodu duruyor: ~/.macwinportal"
