/* Lua's os.execute calls system(), which the iOS SDK marks unavailable.
   build-ipa.sh includes this file ahead of the C sources: os.execute then
   answers that there is no shell. */
#include <stdlib.h>
#define system(cmd) ((void)(cmd), -1)
