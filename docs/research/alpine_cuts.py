"""The approved KAI-SM03-B edit, in timeline order, with exclusive out points."""
MONTAGE = ((0,0,96),(2,0,72),(8,19,43),(4,43,116),(5,0,72),(3,33,117),(1,32,116))
SHOTS = {i:[start,end] for i,start,end in MONTAGE}
FRAMES = sum(end-start for i,start,end in MONTAGE)
