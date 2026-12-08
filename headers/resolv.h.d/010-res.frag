@@owns-macro res_init res_nclose res_ninit _res b64_ntop b64_pton
@@owns-macro dn_count_labels fp_nquery fp_query fp_resstat hostalias loc_aton loc_ntoa p_cdname p_cdnname p_class p_fqname p_fqnname p_option p_query p_rcode p_time p_type putlong putshort res_close res_hostalias res_isourserver res_nameinquery res_queriesmatch res_randomid sym_ntop sym_ntos sym_ston
/* The resolver's public names for the exported __* functions (declared above) and _res, in one block: the
   reference defines them in this order, which `cc -E -dD` shows (HEADERS-STAGE2-GAPS-S). */
@@when _res
# define _res (*__res_state ())
# define fp_nquery __fp_nquery
# define fp_query __fp_query
# define hostalias __hostalias
# define p_query __p_query
# define res_close __res_close
# define res_init __res_init
# define res_isourserver __res_isourserver
# define b64_ntop __b64_ntop
# define b64_pton __b64_pton
# define dn_count_labels __dn_count_labels
# define fp_resstat __fp_resstat
# define loc_aton __loc_aton
# define loc_ntoa __loc_ntoa
# define p_cdname __p_cdname
# define p_cdnname __p_cdnname
# define p_class __p_class
# define p_fqname __p_fqname
# define p_fqnname __p_fqnname
# define p_option __p_option
# define p_time __p_time
# define p_type __p_type
# define p_rcode __p_rcode
# define putlong __putlong
# define putshort __putshort
# define res_hostalias __res_hostalias
# define res_nameinquery __res_nameinquery
# define res_nclose __res_nclose
# define res_ninit __res_ninit
# define res_queriesmatch __res_queriesmatch
# define res_randomid __res_randomid
# define sym_ntop __sym_ntop
# define sym_ntos __sym_ntos
# define sym_ston __sym_ston
#endif
