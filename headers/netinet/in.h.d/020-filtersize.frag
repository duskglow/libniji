@@owns GROUP_FILTER_SIZE IP_MSFILTER_SIZE
/* RFC 3678 section 8.2: the size of a source-filter request with `numsrc` sources. */
@@if GROUP_FILTER_SIZE
# define GROUP_FILTER_SIZE(numsrc) (sizeof (struct group_filter) - sizeof (struct sockaddr_storage) + (numsrc) * sizeof (struct sockaddr_storage))
#endif
@@if IP_MSFILTER_SIZE
# define IP_MSFILTER_SIZE(numsrc) (sizeof (struct ip_msfilter) - sizeof (struct in_addr) + (numsrc) * sizeof (struct in_addr))
#endif
