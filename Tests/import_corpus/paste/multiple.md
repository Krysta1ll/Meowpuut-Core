```
@meow 6.0
palette light {
  deck: #F0F0F0
}
```

```meow
@meow 8.0
params { radius: num = 8 in 4..14 step 2 }
palette light {
  deck: #F0F0F0
}
keycap {
  style: radius ${radius}pt
}
```
