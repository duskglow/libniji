/* A static program that references these names only weakly (as a compiler runtime's thread and
 * signal calls and a pthread_cleanup_push frame do) and nothing else of the threads API: it
 * prints how many of them the link resolved (D-22.16, cxx_throw_products.rs). */
#include <stdio.h>

extern char __pthread_unwind_next[] __attribute__((weak));
extern char pthread_mutex_lock[] __attribute__((weak));
extern char pthread_mutex_unlock[] __attribute__((weak));
extern char pthread_sigmask[] __attribute__((weak));

int main(void) {
	char *const names[] = { __pthread_unwind_next, pthread_mutex_lock, pthread_mutex_unlock, pthread_sigmask };
	int found = 0;
	for (unsigned i = 0; i < sizeof names / sizeof names[0]; i++)
		found += names[i] != 0;
	printf("weak names resolved=%d\n", found);
	return 0;
}
