# patched copies: head libc with the text segment reaching the next page (no hole), base libc with head's text size (hole)
W=~/work/TKCB; R=~/work/LOADER-FILES-TRUST-4
mkdir -p $W/c/LhChP $W/c/LbCbP
cp $W/c/LhCh/* $W/c/LhChP/; cp $W/c/LbCb/* $W/c/LbCbP/
python3 -I $W/phpatch.py $W/c/LhChP/libc.so.6 0x3cf080
python3 -I $W/phpatch.py $W/c/LbCbP/libc.so.6 0x3cf000
for v in base head nostart; do echo "ld.so $v"; readelf -lW $R/$v/target/niji/ld-linux-x86-64.so.2 | grep LOAD | awk '{print $2,$3,$5,$6,$7}'; done
