@@owns DL_CALL_FCT
/* A call through a pointer into a loaded object (libniji keeps no per-call profile of loaded objects: the call). */
@@if DL_CALL_FCT
# define DL_CALL_FCT(fctp, args) ((*(fctp)) args)
#endif
