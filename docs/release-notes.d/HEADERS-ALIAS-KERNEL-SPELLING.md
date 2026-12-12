* Headers: a program that defines one name of an alias pair as the other before the header (for example
  `#define ADJ_OFFSET MOD_OFFSET` before <sys/timex.h>, or `#define SIGPOLL SIGIO` before <signal.h>) now gets both
  values, in every order, for all alias pairs; the header's definition replaces the program's, as with MAP_ANONYMOUS.
  <sys/mman.h> and <linux/mman.h> in one unit, either order, give the same redefinition warnings as the reference
  under `-Wsystem-headers`; a program's own F_GETLK keeps F_SETLK and F_SETLKW out of <fcntl.h>.
