@@owns btodb dbtob fs_to_dq_blocks dqoff
/* Quota blocks are 1024 bytes (quotactl(2): dqb_curspace in bytes, the limits in these blocks). */
@@if btodb
# define dbtob(num) ((num) << 10)
# define btodb(num) ((num) >> 10)
# define fs_to_dq_blocks(num, blksize) (((num) * (blksize)) / 1024)
#endif
@@if dqoff
# define dqoff(UID) ((long int) ((UID) * sizeof (struct dqblk)))
#endif
