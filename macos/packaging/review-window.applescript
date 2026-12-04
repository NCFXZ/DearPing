on run argv
 tell application "Finder"
  tell disk (item 1 of argv)
   open
   set w to container window
   set opts to icon view options of w
   set a to position of item "DearPing.app"
   set b to position of item "Applications"
   set dims to bounds of w
   return {id of w, icon size of opts, text size of opts, item 1 of a, item 2 of a, item 1 of b, item 2 of b, item 1 of dims, item 2 of dims, item 3 of dims, item 4 of dims}
  end tell
 end tell
end run
