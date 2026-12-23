@@owns inb inw inl inb_p inw_p inl_p outb outw outl outb_p outw_p outl_p insb insw insl outsb outsw outsl
/* outb(2): x86 port I/O static inline helpers (for programs granted access via ioperm(2)/iopl(2)). Value precedes
   port in out*; port precedes other arguments in in*, ins*, outs*. The _p variants pause via a write to diagnostic
   port 0x80; string forms use rep ins/outs (DF=0 per x86-64 psABI). */
#if defined __x86_64__ || defined __i386__
static __inline unsigned char
inb (unsigned short int __port)
{
  unsigned char __v;
  __asm__ __volatile__ ("inb %w1,%0" : "=a" (__v) : "Nd" (__port));
  return __v;
}

static __inline unsigned char
inb_p (unsigned short int __port)
{
  unsigned char __v;
  __asm__ __volatile__ ("inb %w1,%0\n\toutb %%al,$0x80" : "=a" (__v) : "Nd" (__port));
  return __v;
}

static __inline unsigned short int
inw (unsigned short int __port)
{
  unsigned short int __v;
  __asm__ __volatile__ ("inw %w1,%0" : "=a" (__v) : "Nd" (__port));
  return __v;
}

static __inline unsigned short int
inw_p (unsigned short int __port)
{
  unsigned short int __v;
  __asm__ __volatile__ ("inw %w1,%0\n\toutb %%al,$0x80" : "=a" (__v) : "Nd" (__port));
  return __v;
}

static __inline unsigned int
inl (unsigned short int __port)
{
  unsigned int __v;
  __asm__ __volatile__ ("inl %w1,%0" : "=a" (__v) : "Nd" (__port));
  return __v;
}

static __inline unsigned int
inl_p (unsigned short int __port)
{
  unsigned int __v;
  __asm__ __volatile__ ("inl %w1,%0\n\toutb %%al,$0x80" : "=a" (__v) : "Nd" (__port));
  return __v;
}

static __inline void
outb (unsigned char __value, unsigned short int __port)
{
  __asm__ __volatile__ ("outb %b0,%w1" : : "a" (__value), "Nd" (__port));
}

static __inline void
outb_p (unsigned char __value, unsigned short int __port)
{
  __asm__ __volatile__ ("outb %b0,%w1\n\toutb %%al,$0x80" : : "a" (__value), "Nd" (__port));
}

static __inline void
outw (unsigned short int __value, unsigned short int __port)
{
  __asm__ __volatile__ ("outw %w0,%w1" : : "a" (__value), "Nd" (__port));
}

static __inline void
outw_p (unsigned short int __value, unsigned short int __port)
{
  __asm__ __volatile__ ("outw %w0,%w1\n\toutb %%al,$0x80" : : "a" (__value), "Nd" (__port));
}

static __inline void
outl (unsigned int __value, unsigned short int __port)
{
  __asm__ __volatile__ ("outl %0,%w1" : : "a" (__value), "Nd" (__port));
}

static __inline void
outl_p (unsigned int __value, unsigned short int __port)
{
  __asm__ __volatile__ ("outl %0,%w1\n\toutb %%al,$0x80" : : "a" (__value), "Nd" (__port));
}

static __inline void
insb (unsigned short int __port, void *__addr, unsigned long int __count)
{
  __asm__ __volatile__ ("rep insb" : "+D" (__addr), "+c" (__count) : "d" (__port) : "memory");
}

static __inline void
insw (unsigned short int __port, void *__addr, unsigned long int __count)
{
  __asm__ __volatile__ ("rep insw" : "+D" (__addr), "+c" (__count) : "d" (__port) : "memory");
}

static __inline void
insl (unsigned short int __port, void *__addr, unsigned long int __count)
{
  __asm__ __volatile__ ("rep insl" : "+D" (__addr), "+c" (__count) : "d" (__port) : "memory");
}

static __inline void
outsb (unsigned short int __port, const void *__addr, unsigned long int __count)
{
  __asm__ __volatile__ ("rep outsb" : "+S" (__addr), "+c" (__count) : "d" (__port) : "memory");
}

static __inline void
outsw (unsigned short int __port, const void *__addr, unsigned long int __count)
{
  __asm__ __volatile__ ("rep outsw" : "+S" (__addr), "+c" (__count) : "d" (__port) : "memory");
}

static __inline void
outsl (unsigned short int __port, const void *__addr, unsigned long int __count)
{
  __asm__ __volatile__ ("rep outsl" : "+S" (__addr), "+c" (__count) : "d" (__port) : "memory");
}
#endif
